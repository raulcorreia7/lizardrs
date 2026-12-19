use super::common::is_code;
use super::javascript;
use crate::analysis::AnalysisContext;
use crate::model::FunctionInfo;
use crate::token::{tokenize_c_like, tokenize_javascript, tokenize_tsx, Token};

pub(crate) fn tokenize(source: &str) -> Vec<Token> {
    tokenize_markup(source, false)
}

pub(crate) fn tokenize_svelte(source: &str) -> Vec<Token> {
    tokenize_markup(source, true)
}

fn tokenize_markup(source: &str, svelte: bool) -> Vec<Token> {
    let mut result = Vec::new();
    let mut position = 0;
    let mut raw_style = false;
    while let Some(relative_start) = source[position..].find("<script") {
        let start = position + relative_start;
        emit_markup(&source[position..start], &mut result, svelte, &mut raw_style);
        let Some(tag_end) = source[start..].find('>') else {
            emit_markup(&source[start..], &mut result, svelte, &mut raw_style);
            break;
        };
        let code_start = start + tag_end + 1;
        result.push(Token::new(&source[start..code_start]));
        let script_tokenizer: fn(&str) -> Vec<Token> =
            if is_tsx_script(&source[start..code_start]) {
                tokenize_tsx
            } else {
                tokenize_javascript
            };
        let Some(relative_end) = source[code_start..].find("</script>") else {
            let remainder = &source[code_start..];
            if let Some(close) = remainder.rfind("</") {
                if remainder[close..].len() == "</script".len()
                    && remainder[close..].starts_with("</script")
                {
                    result.extend(script_tokenizer(&remainder[..close]));
                    result.push(Token::new("</script>"));
                    position = source.len();
                    break;
                }
            }
            result.extend(script_tokenizer(remainder));
            position = source.len();
            break;
        };
        let code_end = code_start + relative_end;
        result.extend(script_tokenizer(&source[code_start..code_end]));
        result.push(Token::new("</script>"));
        position = code_end + "</script>".len();
    }
    if position < source.len() {
        emit_markup(&source[position..], &mut result, svelte, &mut raw_style);
    }
    result
}

pub(crate) fn analyze(
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
    svelte: bool,
) -> Result<(), String> {
    let mut script: Option<(Vec<Token>, bool)> = None;
    let mut script_seen = false;
    let mut markup_start = None;
    let mut markup_end = 0;
    for token in tokens {
        if token.text.starts_with("<script") {
            script_seen = true;
            script = Some((Vec::new(), is_module_script(&token.text)));
            continue;
        }
        if token.text == "</script>" {
            if let Some((tokens, module)) = script.take() {
                analyze_script(tokens, module, context, svelte)?;
            }
            continue;
        }
        if let Some((tokens, _)) = script.as_mut() {
            tokens.push(token);
        } else {
            let code = is_code(&token) && !token.text.trim().is_empty();
            let _ = context.process_token(token);
            if svelte && code {
                markup_start.get_or_insert(context.current_line);
                markup_end = context.current_line;
            }
        }
    }
    if let Some((tokens, module)) = script.take() {
        analyze_script(tokens, module, context, svelte)?;
    }
    if svelte && !script_seen {
        if let Some(start) = markup_start {
            add_markup_component(context, start, markup_end);
        }
    }
    Ok(())
}

fn add_markup_component(context: &mut AnalysisContext, start_line: i64, end_line: i64) {
    let metrics = context.current_function.clone();
    if metrics.token_count <= 1 {
        return;
    }
    let mut component = FunctionInfo::new(
        "(component)",
        context.fileinfo.filename.clone(),
        start_line,
    );
    component.nloc = (metrics.nloc - 1).max(0);
    component.token_count = metrics.token_count - 1;
    component.cyclomatic_complexity = metrics.cyclomatic_complexity;
    component.end_line = end_line;
    context.fileinfo.function_list.push(component);
}

fn analyze_script(
    tokens: Vec<Token>,
    module: bool,
    context: &mut AnalysisContext,
    svelte: bool,
) -> Result<(), String> {
    let first_function = context.fileinfo.function_list.len();
    let component_tokens = (svelte && !module).then(|| component_token_count(&tokens));
    let start_line = context.current_line;
    let (component_start, component_end) = component_bounds(&tokens, start_line);
    javascript::analyze("script", tokens, context)?;
    if let Some(token_count) = component_tokens {
        add_component(
            context,
            first_function,
            token_count,
            component_start,
            component_end,
        );
    }
    Ok(())
}

fn is_tsx_script(tag: &str) -> bool {
    let attributes = tag
        .strip_prefix("<script")
        .unwrap_or(tag)
        .trim_end_matches('>');
    attributes.split_whitespace().any(|attribute| {
        attribute.strip_prefix("lang=").is_some_and(|value| {
            matches!(
                value.trim_matches(|character| matches!(character, '"' | '\'')),
                "tsx" | "jsx"
            )
        })
    })
}

fn is_module_script(tag: &str) -> bool {
    let attributes = tag
        .strip_prefix("<script")
        .unwrap_or(tag)
        .trim_end_matches('>');
    attributes.split_whitespace().any(|attribute| {
        if attribute == "module" {
            return true;
        }
        let Some(value) = attribute.strip_prefix("context=") else {
            return false;
        };
        let value = value.trim_matches(|character| matches!(character, '"' | '\''));
        decode_numeric_references(value) == "module"
    })
}

fn decode_numeric_references(value: &str) -> String {
    let mut decoded = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(start) = rest.find("&#") {
        decoded.push_str(&rest[..start]);
        let entity = &rest[start..];
        let Some(end) = entity.find(';') else {
            decoded.push_str(entity);
            return decoded;
        };
        let number = &entity[2..end];
        let (radix, digits) = if let Some(hex) = number
            .strip_prefix('x')
            .or_else(|| number.strip_prefix('X'))
        {
            (16, hex)
        } else {
            (10, number)
        };
        let digits = digits.trim_start_matches('0');
        let digits = if digits.is_empty() { "0" } else { digits };
        if let Ok(code) = u32::from_str_radix(digits, radix) {
            if let Some(character) = char::from_u32(code) {
                decoded.push(character);
                rest = &entity[end + 1..];
                continue;
            }
        }
        decoded.push_str(&entity[..=end]);
        rest = &entity[end + 1..];
    }
    decoded.push_str(rest);
    decoded
}

fn component_token_count(tokens: &[Token]) -> usize {
    let mut count = 0;
    for token in tokens {
        if !is_code(token) || token.text.trim().is_empty() {
            continue;
        }
        count += 1;
        if token.text == "(" {
            break;
        }
    }
    count
}

fn component_bounds(tokens: &[Token], start_line: i64) -> (i64, i64) {
    let mut line = start_line;
    let mut first = None;
    let mut last = start_line;
    for token in tokens {
        if is_code(token) && !token.text.trim().is_empty() {
            first.get_or_insert(line);
            last = line;
        }
        line += token.newline_count();
    }
    (first.unwrap_or(start_line), last)
}

fn add_component(
    context: &mut AnalysisContext,
    first_function: usize,
    token_count: usize,
    fallback_start: i64,
    fallback_end: i64,
) {
    if token_count == 0 {
        return;
    }
    let functions = &context.fileinfo.function_list[first_function..];
    let (start_line, end_line) = match (functions.first(), functions.last()) {
        (Some(first), Some(last)) => (first.start_line, last.end_line),
        _ => (fallback_start, fallback_end),
    };
    let mut component = FunctionInfo::new(
        "(component)",
        context.fileinfo.filename.clone(),
        start_line,
    );
    component.nloc = 1;
    component.token_count = token_count as i64;
    component.end_line = end_line;
    context.fileinfo.function_list.push(component);
}

fn emit_markup(text: &str, result: &mut Vec<Token>, svelte: bool, raw_style: &mut bool) {
    for ending in text.split_inclusive('\n') {
        let content = ending.strip_suffix('\n').unwrap_or(ending);
        let content = content.strip_suffix('\r').unwrap_or(content);
        if svelte {
            emit_expressions(content, result, raw_style);
        }
        if ending.ends_with('\n') {
            result.extend(tokenize_c_like("\n"));
        } else if ending.ends_with('\r') {
            result.extend(tokenize_c_like("\r"));
        }
    }
}

fn emit_expressions(text: &str, result: &mut Vec<Token>, raw_style: &mut bool) {
    let mut position = 0;
    while position < text.len() {
        if *raw_style {
            let Some(end) = text[position..].find("</style>") else {
                return;
            };
            *raw_style = false;
            position += end + "</style>".len();
            continue;
        }
        let style = text[position..].find("<style");
        let brace = text[position..].find('{');
        match (style, brace) {
            (Some(style), Some(brace)) if style < brace => {
                *raw_style = true;
                position += style + "<style".len();
            }
            (Some(style), _) => {
                *raw_style = true;
                position += style + "<style".len();
            }
            (None, Some(brace)) => {
                let start = position + brace;
                let Some(end) = markup_expression_end(text, start) else {
                    return;
                };
                let inner = &text[start + 1..end];
                if !inner.trim().is_empty() {
                    result.extend(tokenize_javascript(inner));
                    result.push(Token::new(";"));
                }
                position = end + 1;
            }
            _ => return,
        }
    }
}

fn markup_expression_end(text: &str, start: usize) -> Option<usize> {
    let mut depth = 0_usize;
    let mut quote = None;
    let mut escaped = false;
    for (relative, character) in text[start..].char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if character == '\\' {
            escaped = true;
            continue;
        }
        if let Some(delimiter) = quote {
            if character == delimiter {
                quote = None;
            }
            continue;
        }
        if matches!(character, '"' | '\'') {
            quote = Some(character);
            continue;
        }
        match character {
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(start + relative);
                }
            }
            _ => {}
        }
    }
    None
}
