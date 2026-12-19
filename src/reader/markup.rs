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

pub(crate) fn is_module_script(tag: &str) -> bool {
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
    if svelte {
        emit_svelte_markup(text, result, raw_style);
        return;
    }
    for ending in text.split_inclusive('\n') {
        if ending.ends_with('\n') {
            result.extend(tokenize_c_like("\n"));
        } else if ending.ends_with('\r') {
            result.extend(tokenize_c_like("\r"));
        }
    }
}

fn emit_svelte_markup(text: &str, result: &mut Vec<Token>, raw_style: &mut bool) {
    let mut position = 0;
    let mut blocks = Vec::new();
    while position < text.len() {
        if *raw_style {
            let Some(end) = text[position..].find("</style>") else {
                emit_svelte_newlines(&text[position..], result);
                break;
            };
            emit_svelte_newlines(&text[position..position + end], result);
            position += end + "</style>".len();
            *raw_style = false;
            continue;
        }
        let rest = &text[position..];
        if rest.starts_with("<!--") {
            let end = rest.find("-->").map_or(rest.len(), |end| end + 3);
            emit_svelte_newlines(&rest[..end], result);
            position += end;
            continue;
        }
        if rest.starts_with("<style") {
            *raw_style = true;
            position += "<style".len();
            continue;
        }
        let character = rest.chars().next().expect("nonempty markup remainder");
        if rest.starts_with("\r\n") {
            result.push(Token::newline());
            position += 2;
            continue;
        }
        if matches!(character, '\n' | '\r') {
            result.push(Token::newline());
            position += character.len_utf8();
            continue;
        }
        if character == '{' {
            let Some(end) = markup_expression_end(text, position) else {
                emit_svelte_newlines(&text[position..], result);
                break;
            };
            emit_svelte_tag(&text[position..=end], result, &mut blocks);
            position = end + 1;
            continue;
        }
        position += character.len_utf8();
    }
    for block in blocks.iter().rev() {
        if block != "key" {
            result.push(Token::new("}"));
        }
    }
}

fn emit_svelte_newlines(text: &str, result: &mut Vec<Token>) {
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        if character == '\r' {
            if characters.peek() == Some(&'\n') {
                characters.next();
            }
            result.push(Token::newline());
        } else if character == '\n' {
            result.push(Token::newline());
        }
    }
}

fn emit_svelte_tag(tag: &str, result: &mut Vec<Token>, blocks: &mut Vec<String>) {
    let inner = &tag[1..tag.len() - 1];
    let head_start = inner.len() - inner.trim_start().len();
    let Some(marker) = inner[head_start..].chars().next() else {
        emit_ended_svelte_source(inner, result, true);
        return;
    };
    if matches!(marker, '#' | '@' | '/')
        && (inner[head_start..].starts_with("/*") || inner[head_start..].starts_with("//"))
    {
        emit_ended_svelte_source(inner, result, true);
        return;
    }

    let (kind, code_start) = match marker {
        '#' | '@' | '/' => {
            let word_start = head_start + 1;
            let word_end = svelte_word_end(inner, word_start);
            (format!("{marker}{}", &inner[word_start..word_end]), word_end)
        }
        ':' => {
            let word_start = head_start + 1;
            let word_end = svelte_word_end(inner, word_start);
            let word = &inner[word_start..word_end];
            if word == "else" {
                let mut cursor = word_end;
                while cursor < inner.len() {
                    let character = inner[cursor..].chars().next().expect("nonempty suffix");
                    if !character.is_whitespace() {
                        break;
                    }
                    cursor += character.len_utf8();
                }
                let if_end = svelte_word_end(inner, cursor);
                if if_end == cursor + 2 && &inner[cursor..if_end] == "if" {
                    (":elseif".to_owned(), if_end)
                } else {
                    (":else".to_owned(), word_end)
                }
            } else {
                (format!(":{word}"), word_end)
            }
        }
        _ => {
            emit_ended_svelte_source(inner, result, true);
            return;
        }
    };

    if kind.len() == 1 || (kind.starts_with('/') && !blocks.iter().any(|block| block == &kind[1..])) {
        emit_svelte_newlines(inner, result);
        return;
    }
    if !matches!(
        kind.as_str(),
        "#if" | "#each" | "#await" | "#key" | "#snippet" | ":else" | ":elseif"
            | ":then" | ":catch" | "@const" | "@html" | "@render" | "@debug"
            | "@attach"
    ) && !kind.starts_with('/')
    {
        emit_svelte_newlines(inner, result);
        return;
    }

    emit_svelte_newlines(&inner[..head_start], result);
    let code = &inner[code_start..];
    if kind.starts_with('/') {
        emit_svelte_newlines(code, result);
        let name = &kind[1..];
        while let Some(block) = blocks.pop() {
            if block != "key" {
                result.push(Token::new("}"));
            }
            if block == name {
                break;
            }
        }
        return;
    }

    let (main, tail) = split_svelte_tail(tokenize_javascript(code));
    match kind.as_str() {
        "#if" => {
            result.push(Token::new("if"));
            result.push(Token::new("("));
            result.extend(main);
            result.push(Token::new(")"));
            result.push(Token::new("{"));
            blocks.push("if".to_owned());
        }
        "#each" => {
            let mut main = main;
            if let Some(separator) = split_svelte_word(&main, "as") {
                main[separator] = Token::new(";");
            }
            result.push(Token::new("for"));
            result.push(Token::new("("));
            result.extend(main);
            result.push(Token::new(")"));
            result.push(Token::new("{"));
            blocks.push("each".to_owned());
        }
        "#await" => {
            result.push(Token::new("try"));
            result.push(Token::new("{"));
            if let Some(separator) = split_svelte_word_any(&main, &["then", "catch"]) {
                let mut before = main;
                let after = before.split_off(separator + 1);
                let separator = before.pop().expect("await separator");
                result.extend(ended_svelte_tokens(before, true));
                if separator.text == "then" {
                    result.extend(ended_svelte_tokens(after, true));
                } else {
                    emit_svelte_catch(after, result);
                }
            } else {
                result.extend(ended_svelte_tokens(main, true));
            }
            blocks.push("await".to_owned());
        }
        "#key" => {
            result.extend(ended_svelte_tokens(main, true));
            blocks.push("key".to_owned());
        }
        "#snippet" => {
            result.push(Token::new("function"));
            result.extend(main);
            result.push(Token::new("{"));
            blocks.push("snippet".to_owned());
        }
        ":else" => {
            if matches!(blocks.last().map(String::as_str), Some("if" | "each")) {
                result.push(Token::new("}"));
                result.push(Token::new("else"));
                result.push(Token::new("{"));
            }
        }
        ":elseif" => {
            if blocks.last().map(String::as_str) == Some("if") {
                result.push(Token::new("}"));
                result.push(Token::new("else"));
                result.push(Token::new("if"));
                result.push(Token::new("("));
                result.extend(main);
                result.push(Token::new(")"));
                result.push(Token::new("{"));
            }
        }
        ":then" => result.extend(ended_svelte_tokens(main, true)),
        ":catch" => emit_svelte_catch(main, result),
        "@const" => {
            result.push(Token::new("const"));
            result.extend(ended_svelte_tokens(main, false));
        }
        "@html" | "@render" | "@debug" | "@attach" => {
            result.extend(ended_svelte_tokens(main, true));
        }
        _ => {}
    }
    result.extend(tail);
}

fn emit_ended_svelte_source(source: &str, result: &mut Vec<Token>, grouped: bool) {
    let (main, tail) = split_svelte_tail(tokenize_javascript(source));
    result.extend(ended_svelte_tokens(main, grouped));
    result.extend(tail);
}

fn split_svelte_tail(mut tokens: Vec<Token>) -> (Vec<Token>, Vec<Token>) {
    let mut last = tokens.len();
    while last > 0 {
        let token = &tokens[last - 1];
        if token.is_whitespace() || token.is_newline() || token.is_comment() {
            last -= 1;
        } else {
            break;
        }
    }
    let tail = tokens.split_off(last);
    (tokens, tail)
}

fn ended_svelte_tokens(tokens: Vec<Token>, grouped: bool) -> Vec<Token> {
    let first_code = tokens
        .iter()
        .find(|token| token.is_code() && !token.text.trim().is_empty());
    let Some(first_code) = first_code else {
        return tokens;
    };
    let wrap = grouped
        && (first_code.text == "{" || split_svelte_word(&tokens, ",").is_some());
    let mut result = Vec::with_capacity(tokens.len() + 3);
    if wrap {
        result.push(Token::new("("));
    }
    result.extend(tokens);
    if wrap {
        result.push(Token::new(")"));
    }
    result.push(Token::new(";"));
    result
}

fn emit_svelte_catch(tokens: Vec<Token>, result: &mut Vec<Token>) {
    result.push(Token::new("}"));
    result.push(Token::new("catch"));
    if tokens
        .iter()
        .any(|token| token.is_code() && !token.text.trim().is_empty())
    {
        result.push(Token::new("("));
        result.extend(tokens);
        result.push(Token::new(")"));
    } else {
        result.extend(tokens);
    }
    result.push(Token::new("{"));
}

fn svelte_word_end(text: &str, start: usize) -> usize {
    let mut end = start;
    for (index, character) in text[start..].char_indices() {
        if character.is_alphanumeric() || matches!(character, '_' | '$') {
            end = start + index + character.len_utf8();
        } else {
            break;
        }
    }
    end
}

fn split_svelte_word(tokens: &[Token], word: &str) -> Option<usize> {
    split_svelte_word_any(tokens, &[word])
}

fn split_svelte_word_any(tokens: &[Token], words: &[&str]) -> Option<usize> {
    let mut depth = 0_i64;
    let mut found = None;
    let mut previous = None;
    for (index, token) in tokens.iter().enumerate() {
        let text = token.text.as_str();
        if matches!(text, "(" | "[" | "{" | "${") {
            depth += 1;
        } else if matches!(text, ")" | "]" | "}") {
            depth -= 1;
        } else if depth == 0
            && words.contains(&text)
            && !matches!(previous, Some(".") | Some("?."))
        {
            found = Some(index);
        }
        if !token.is_whitespace() && !token.is_newline() {
            previous = Some(text);
        }
    }
    found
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
