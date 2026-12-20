use super::common::{is_code, previous_code};
use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_script, SoftKeyword, Token};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["py"],
    language_names: &["python"],
    conditions: &[
        "if", "elif", "for", "while", "except", "finally", "and", "or", "case",
    ],
    tokenize: tokenize_python,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

struct PendingFunction {
    name_index: usize,
    open: usize,
    close: usize,
    colon: usize,
    type_parameters: Option<(usize, usize)>,
    start_line: i64,
    indent: usize,
    inline_suite: bool,
    started: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ParameterState {
    Declaration,
    Default,
    TypeAnnotation,
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    analyze_keyword("def", tokens, context)
}

pub(crate) fn analyze_keyword(
    keyword: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let python = context.language_names.iter().any(|name| name == "python");
    let mut pending: Option<PendingFunction> = None;
    let mut invalid_active = false;
    let mut indents = vec![0_usize];
    let mut physical_line_start = true;
    let mut indentation = 0_usize;
    let mut statement_indent = 0_usize;
    let mut line_code_count = 0_usize;
    let mut delimiter_depth = 0_usize;
    let mut inline_suite = false;
    let mut index = 0;

    while index < tokens.len() {
        let token = &tokens[index];
        if token.is_newline() {
            if inline_suite && delimiter_depth == 0 {
                finish_inline_suite(context);
                inline_suite = false;
            }
            let _ = context.process_token_ref(token);
            physical_line_start = true;
            indentation = 0;
            line_code_count = 0;
            if delimiter_depth == 0 {
                statement_indent = 0;
                context.current_indent = 0;
            }
            index += 1;
            continue;
        }
        if token.is_whitespace() {
            if physical_line_start {
                indentation += whitespace_width(&token.text);
            }
            index += 1;
            continue;
        }
        if token.is_comment() {
            if python {
                if let Some(directive) = python_forgive_comment(&token.text) {
                    let mut normalized = token.clone();
                    normalized.text = directive;
                    let _ = context.process_token_ref(&normalized);
                    index += 1;
                    continue;
                }
            }
            let _ = context.process_token_ref(token);
            index += 1;
            continue;
        }

        if physical_line_start
            && delimiter_depth > 0
            && matches!(token.text.as_str(), "def" | "class")
        {
            delimiter_depth = 0;
        }
        let continuation = is_continuation(token);
        let statement_start = physical_line_start && delimiter_depth == 0 && !continuation;
        if statement_start {
            statement_indent = indentation;
            context.current_indent = statement_indent;
            if context.current_function.name == "*global*"
                || context.current_function.long_name.ends_with(')')
            {
                set_python_nesting(context, &mut indents, indentation, &token.text);
            }
            physical_line_start = false;
            line_code_count = 0;
        } else if physical_line_start {
            context.current_indent = statement_indent;
            physical_line_start = false;
        }

        if continuation {
            context.current_indent = statement_indent;
            let _ = context.process_token_ref(token);
            line_code_count += 1;
            index += 1;
            continue;
        }

        let async_declaration = line_code_count == 1
            && previous_code(&tokens, index)
                .is_some_and(|previous| tokens[previous].text == "async");
        if token.text == keyword && (statement_start || async_declaration) {
            pending = python_declaration(
                &tokens,
                index,
                statement_indent,
                context.current_line,
            )
            .or_else(|| {
                invalid_python_declaration(&tokens, index, statement_indent, context.current_line)
            });
        }

        let processed = context.process_token_ref(token);
        let did_process = processed.is_some();
        if did_process
            && pending
                .as_ref()
                .is_some_and(|declaration| !declaration.started && declaration.name_index == index)
        {
            let invalid_declaration = pending
                .as_ref()
                .is_some_and(|declaration| declaration.colon == usize::MAX);
            if invalid_active {
                discard_invalid_function(context);
            }
            start_python_function(context, &tokens[index].text, python);
            pending.as_mut().expect("pending declaration").started = true;
            invalid_active = invalid_declaration;
        }

        match token.text.as_str() {
            "(" | "[" | "{" => delimiter_depth += 1,
            ")" | "]" | "}" => delimiter_depth = delimiter_depth.saturating_sub(1),
            _ => {}
        }

        if did_process
            && pending
                .as_ref()
                .is_some_and(|declaration| declaration.started && declaration.colon == index)
        {
            let declaration = pending.take().expect("pending declaration");
            append_declaration(context, &tokens, &declaration);
            inline_suite = declaration.inline_suite;
        }
        line_code_count += 1;
        index += 1;
    }

    if inline_suite {
        finish_inline_suite(context);
    }
    while indents.len() > 1 {
        indents.pop();
        context.pop_nesting();
    }
    Ok(())
}

fn discard_invalid_function(context: &mut AnalysisContext) {
    context.pending_function = false;
    context.current_function = context
        .stacked_functions
        .pop()
        .unwrap_or_else(|| context.global_pseudo_function.clone());
}

fn start_python_function(context: &mut AnalysisContext, name: &str, python: bool) {
    context.start_function(name);
    // Python attaches the function nesting when the indented body starts.
    context.nesting_stack.pop();
    context.pending_function = true;
    if python {
        context.current_function.defined_in_function = false;
    }
}

fn finish_inline_suite(context: &mut AnalysisContext) {
    context.add_bare_nesting();
    context.pop_nesting();
}

fn set_python_nesting(
    context: &mut AnalysisContext,
    indents: &mut Vec<usize>,
    spaces: usize,
    token: &str,
) {
    while indents.last().is_some_and(|indent| *indent > spaces) && !token.starts_with(')') {
        indents.pop();
        context.pop_nesting();
    }
    if indents.last().is_some_and(|indent| *indent < spaces) {
        indents.push(spaces);
        context.add_bare_nesting();
    }
}

fn invalid_python_declaration(
    tokens: &[Token],
    def_index: usize,
    indent: usize,
    start_line: i64,
) -> Option<PendingFunction> {
    let name_index = next_python_code(tokens, def_index + 1)?;
    if !is_python_identifier(&tokens[name_index].text) {
        return None;
    }
    Some(PendingFunction {
        name_index,
        open: usize::MAX,
        close: usize::MAX,
        colon: usize::MAX,
        type_parameters: None,
        start_line,
        indent,
        inline_suite: false,
        started: false,
    })
}

fn python_declaration(
    tokens: &[Token],
    def_index: usize,
    indent: usize,
    start_line: i64,
) -> Option<PendingFunction> {
    let name_index = next_python_code(tokens, def_index + 1)?;
    if !is_python_identifier(&tokens[name_index].text) {
        return None;
    }

    let mut cursor = next_python_code(tokens, name_index + 1)?;
    let mut type_parameters = None;
    if tokens[cursor].text == "[" {
        let close = matching_python_delimiter(tokens, cursor)?;
        type_parameters = Some((cursor, close));
        cursor = next_python_code(tokens, close + 1)?;
    }
    if tokens[cursor].text != "(" {
        return None;
    }
    let open = cursor;
    let close = matching_python_delimiter(tokens, open)?;
    let colon = python_header_colon(tokens, close)?;
    let inline_suite = python_inline_suite(tokens, colon);
    Some(PendingFunction {
        name_index,
        open,
        close,
        colon,
        type_parameters,
        start_line,
        indent,
        inline_suite,
        started: false,
    })
}

fn python_header_colon(tokens: &[Token], close: usize) -> Option<usize> {
    let mut cursor = next_python_code(tokens, close + 1)?;
    if tokens[cursor].text == ":" {
        return Some(cursor);
    }
    if tokens[cursor].text != "->" {
        return None;
    }

    cursor = next_python_code(tokens, cursor + 1)?;
    let mut depth = 0_i32;
    let mut lambda_heads = 0_usize;
    while cursor < tokens.len() {
        let token = &tokens[cursor];
        if !is_code(token) || token.is_whitespace() || token.is_comment() || is_continuation(token) {
            cursor += 1;
            continue;
        }
        match token.text.as_str() {
            "def" | "class" if depth == 0 => return None,
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth -= 1,
            "lambda" if depth == 0 => lambda_heads += 1,
            ":" if depth == 0 => {
                if lambda_heads == 0 {
                    return Some(cursor);
                }
                lambda_heads -= 1;
            }
            _ => {}
        }
        cursor += 1;
    }
    None
}

fn python_inline_suite(tokens: &[Token], colon: usize) -> bool {
    for token in &tokens[colon + 1..] {
        if token.is_newline() {
            return false;
        }
        if token.is_whitespace() || token.is_comment() || is_continuation(token) {
            continue;
        }
        if is_code(token) {
            return true;
        }
    }
    false
}

fn append_declaration(
    context: &mut AnalysisContext,
    tokens: &[Token],
    declaration: &PendingFunction,
) {
    if let Some((open, close)) = declaration.type_parameters {
        for token in &tokens[open..=close] {
            if is_code(token) && !is_continuation(token) {
                add_long_token(context, token);
            }
        }
    }
    context.add_to_long_name("(");
    append_parameters(context, &tokens[declaration.open + 1..declaration.close]);
    context.add_to_long_name(" )");
}

fn append_parameters(context: &mut AnalysisContext, tokens: &[Token]) {
    let mut state = ParameterState::Declaration;
    let mut brackets = 0_i32;
    let mut lambda_heads = 0_usize;
    for token in tokens {
        if !is_code(token) || is_continuation(token) {
            continue;
        }
        match state {
            ParameterState::Declaration => match token.text.as_str() {
                "[" => {
                    brackets = 1;
                    state = ParameterState::TypeAnnotation;
                    add_long_token(context, token);
                }
                "(" | "{" | "lambda" => {
                    brackets = 0;
                    lambda_heads = 0;
                    state = ParameterState::Default;
                    process_default_parameter(context, token, &mut brackets, &mut lambda_heads);
                    if brackets < 0 || (brackets == 0 && lambda_heads == 0) {
                        state = ParameterState::Declaration;
                    }
                }
                _ => context.parameter(&token.text, None),
            },
            ParameterState::Default => {
                process_default_parameter(context, token, &mut brackets, &mut lambda_heads);
                if brackets < 0 || (brackets == 0 && lambda_heads == 0) {
                    state = ParameterState::Declaration;
                }
            }
            ParameterState::TypeAnnotation => {
                add_long_token(context, token);
                match token.text.as_str() {
                    "[" => brackets += 1,
                    "]" => brackets -= 1,
                    _ => {}
                }
                if brackets == 0 {
                    state = ParameterState::Declaration;
                }
            }
        }
    }
}

fn process_default_parameter(
    context: &mut AnalysisContext,
    token: &Token,
    brackets: &mut i32,
    lambda_heads: &mut usize,
) {
    if token.text == "," {
        context.add_to_long_name(" ,");
        if let Some(last) = context.current_function.full_parameters.last_mut() {
            last.push_str(" ,");
        }
    } else {
        context.parameter(&token.text, None);
    }
    match token.text.as_str() {
        "(" | "[" | "{" => *brackets += 1,
        ")" | "]" | "}" => *brackets -= 1,
        "lambda" if *brackets == 0 => *lambda_heads += 1,
        ":" if *brackets == 0 && *lambda_heads > 0 => *lambda_heads -= 1,
        _ => {}
    }
}

fn add_long_token(context: &mut AnalysisContext, token: &Token) {
    context.add_to_long_name(" ");
    context.add_to_long_name(&token.text);
}

fn matching_python_delimiter(tokens: &[Token], open: usize) -> Option<usize> {
    let mut closers = vec![match tokens[open].text.as_str() {
        "(" => ")",
        "[" => "]",
        "{" => "}",
        _ => return None,
    }];
    for (index, token) in tokens.iter().enumerate().skip(open + 1) {
        if !is_code(token) || is_continuation(token) {
            continue;
        }
        match token.text.as_str() {
            "(" => closers.push(")"),
            "[" => closers.push("]"),
            "{" => closers.push("}"),
            ")" | "]" | "}" => {
                if closers.last().copied() != Some(token.text.as_str()) {
                    return None;
                }
                closers.pop();
                if closers.is_empty() {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

fn next_python_code(tokens: &[Token], mut index: usize) -> Option<usize> {
    while index < tokens.len() {
        if is_code(&tokens[index])
            && !tokens[index].text.trim().is_empty()
            && !is_continuation(&tokens[index])
        {
            return Some(index);
        }
        index += 1;
    }
    None
}

fn is_python_identifier(text: &str) -> bool {
    let mut characters = text.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    (first.is_alphabetic() || first == '_')
        && characters.all(|character| character.is_alphanumeric() || character == '_')
}

fn python_forgive_comment(text: &str) -> Option<String> {
    let mut directive = text.trim_start();
    while let Some(rest) = directive.strip_prefix('#') {
        directive = rest.trim_start();
    }
    if directive.starts_with("lizard forgive global") {
        Some("#lizard forgive global".to_owned())
    } else if directive.starts_with("lizard forgives(") {
        Some(format!("#{directive}"))
    } else if directive.starts_with("lizard forgive") {
        Some("#lizard forgive".to_owned())
    } else {
        None
    }
}

fn whitespace_width(text: &str) -> usize {
    text.chars()
        .map(|character| if character == '\t' { 8 } else { 1 })
        .sum()
}

fn tokenize_python(source: &str) -> Vec<Token> {
    let tokens = tokenize_script(source);
    let mut result = Vec::with_capacity(tokens.len());
    let mut iterator = tokens.into_iter().peekable();
    while let Some(token) = iterator.next() {
        if token.text == "\\" && iterator.peek().is_some_and(Token::is_newline) {
            let mut joined = token;
            joined.text.push('\n');
            iterator.next();
            result.push(joined);
            continue;
        }
        if token.text == "/" && iterator.peek().is_some_and(|next| next.text == "/") {
            let mut joined = token;
            joined.text.push('/');
            iterator.next();
            if iterator.peek().is_some_and(|next| next.text == "=") {
                joined.text.push('=');
                iterator.next();
            }
            result.push(joined);
            continue;
        }
        if token.text == "/" && iterator.peek().is_some_and(|next| next.text == "/=") {
            let mut joined = token;
            joined.text.push_str("/=");
            iterator.next();
            result.push(joined);
            continue;
        }
        result.push(token);
    }
    mark_python_keywords(&mut result);
    result
}

fn is_continuation(token: &Token) -> bool {
    token.text == "\\\n" || token.text == "\\\r\n"
}

fn mark_python_keywords(tokens: &mut [Token]) {
    let mut at_line_start = true;
    let mut delimiter_depth = 0_usize;
    let mut index = 0;
    while index < tokens.len() {
        if tokens[index].is_newline() {
            if delimiter_depth == 0 {
                at_line_start = true;
            }
            index += 1;
            continue;
        }
        if tokens[index].is_whitespace() {
            index += 1;
            continue;
        }
        if tokens[index].is_comment() {
            at_line_start = false;
            index += 1;
            continue;
        }
        if !tokens[index].is_code() || is_continuation(&tokens[index]) {
            index += 1;
            continue;
        }

        let is_case = tokens[index].text == "case";
        let is_match = tokens[index].text == "match";
        let follows_dot = previous_code(tokens, index)
            .is_some_and(|previous| tokens[previous].text == ".");
        if is_case || is_match {
            let keyword = at_line_start && delimiter_depth == 0 && soft_keyword_header(tokens, index);
            if keyword {
                tokens[index].member_name = false;
                tokens[index].soft_keyword = if is_match {
                    SoftKeyword::Match
                } else {
                    SoftKeyword::Case
                };
            } else {
                tokens[index].soft_keyword = SoftKeyword::None;
                if is_case || at_line_start || follows_dot {
                    tokens[index].member_name = true;
                }
            }
        } else if follows_dot {
            tokens[index].member_name = true;
        }

        match tokens[index].text.as_str() {
            "(" | "[" | "{" => delimiter_depth += 1,
            ")" | "]" | "}" => delimiter_depth = delimiter_depth.saturating_sub(1),
            _ => {}
        }
        at_line_start = false;
        index += 1;
    }
}

fn soft_keyword_header(tokens: &[Token], index: usize) -> bool {
    let mut depth = 0_usize;
    let mut started = false;
    let mut cursor = index + 1;
    while cursor < tokens.len() {
        let token = &tokens[cursor];
        if token.is_newline() {
            if depth == 0 {
                return false;
            }
            cursor += 1;
            continue;
        }
        if token.is_whitespace() || token.is_comment() || !token.is_code() || is_continuation(token) {
            cursor += 1;
            continue;
        }
        let text = token.text.as_str();
        if !started && is_soft_keyword_variable_next(text) {
            return false;
        }
        started = true;
        match text {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth = depth.saturating_sub(1),
            ":" if depth == 0 => return true,
            ";" if depth == 0 => return false,
            "def" | "class" if depth == 0 => return false,
            _ => {}
        }
        cursor += 1;
    }
    false
}

fn is_soft_keyword_variable_next(text: &str) -> bool {
    matches!(
        text,
        "=" | "." | ":" | "," | "+=" | "-=" | "*=" | "/=" | "%=" | "//=" | "**="
            | "&=" | "|=" | "^=" | "<<=" | ">>=" | ":="
    )
}
