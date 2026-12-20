use super::common::{is_code, matching_delimiter, next_code};
use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_with_options, Token, TokenizeOptions};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["sql", "pks", "pkb", "pls", "plb", "pck"],
    language_names: &["plsql", "pl/sql"],
    conditions: &["if", "elsif", "when", "while", "for", "and", "or"],
    tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: true,
    analyze,
};

struct PendingFunction {
    name: String,
    name_index: usize,
    open: Option<usize>,
    close: Option<usize>,
    start_line: i64,
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut pending: Option<PendingFunction> = None;
    let mut active_parameters: Option<(usize, usize)> = None;
    let mut begin_depth = 0usize;
    let mut loop_has_control = false;

    for index in 0..tokens.len() {
        let token = tokens[index].clone();
        if token.text.eq_ignore_ascii_case("procedure")
            || token.text.eq_ignore_ascii_case("function")
        {
            pending = plsql_function(&tokens, index, context.current_line);
        }

        let processed = context.process_token(token);
        let in_body = begin_depth > 0;
        if in_body {
            if let Some(processed_token) = processed.as_ref() {
                if processed_token.text.eq_ignore_ascii_case("for")
                    || processed_token.text.eq_ignore_ascii_case("while")
                {
                    loop_has_control = true;
                } else if processed_token.text.eq_ignore_ascii_case("loop") {
                    if !loop_has_control {
                        context.add_condition(1);
                    }
                    loop_has_control = false;
                } else if processed_token
                    .text
                    .get(..4)
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case("end_"))
                {
                    loop_has_control = false;
                }
            }
        }
        let actual_line = context.current_line;
        if pending.as_ref().is_some_and(|function| function.name_index == index) {
            let function = pending.take().expect("pending PL/SQL function");
            context.current_line = function.start_line;
            context.start_function(&function.name);
            context.current_line = actual_line;
            active_parameters = function.open.zip(function.close);
        }

        if let Some((open, close)) = active_parameters {
            if index == open {
                context.add_to_long_name("(");
                add_parameters(&tokens[open + 1..close], context);
            } else if index == close {
                context.add_to_long_name(")");
                active_parameters = None;
            }
        }

        if let Some(processed) = processed {
            if processed.text.eq_ignore_ascii_case("begin") {
                if begin_depth > 0 {
                    context.add_bare_nesting();
                }
                begin_depth += 1;
            } else if processed.text.eq_ignore_ascii_case("end") {
                if begin_depth > 1 {
                    begin_depth -= 1;
                    context.pop_nesting();
                } else {
                    begin_depth = 0;
                    context.pop_nesting();
                }
            }
        }
    }
    Ok(())
}

fn plsql_function(
    tokens: &[Token],
    keyword: usize,
    start_line: i64,
) -> Option<PendingFunction> {
    let name_index = next_code(tokens, keyword + 1)?;
    if !is_code(&tokens[name_index]) {
        return None;
    }
    let name = tokens[name_index].text.clone();
    let after_name = next_code(tokens, name_index + 1);
    let (open, close) = if after_name.is_some_and(|index| tokens[index].text == "(") {
        let open = after_name.expect("PL/SQL parameter open");
        let close = matching_delimiter(tokens, open, "(", ")")?;
        (Some(open), Some(close))
    } else {
        (None, None)
    };
    Some(PendingFunction {
        name,
        name_index,
        open,
        close,
        start_line,
    })
}

fn add_parameters(tokens: &[Token], context: &mut AnalysisContext) {
    let mut current = Vec::new();
    let mut depth = 0usize;
    for token in tokens
        .iter()
        .filter(|token| is_code(token) && !token.text.trim().is_empty())
    {
        match token.text.as_str() {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth = depth.saturating_sub(1),
            "," if depth == 0 => {
                push_parameter(&mut current, context);
                continue;
            }
            _ => {}
        }
        current.push(token.text.clone());
    }
    push_parameter(&mut current, context);
}

fn push_parameter(current: &mut Vec<String>, context: &mut AnalysisContext) {
    if current.is_empty() {
        return;
    }
    let declaration = current.join(" ");
    let name = current[0].clone();
    if context.current_function.full_parameters.is_empty() {
        context.add_to_long_name(&declaration);
    } else {
        context.add_to_long_name(&format!(", {declaration}"));
    }
    context.current_function.full_parameters.push(declaration);
    context
        .current_function
        .parameter_names
        .get_or_insert_with(Vec::new)
        .push(name);
    current.clear();
}

fn tokenize(source: &str) -> Vec<Token> {
    let tokens = tokenize_with_options(
        source,
        TokenizeOptions {
            plsql: true,
            ..TokenizeOptions::default()
        },
    );
    normalize_plsql_tokens(tokens)
}

fn normalize_plsql_tokens(tokens: Vec<Token>) -> Vec<Token> {
    let mut merged = Vec::with_capacity(tokens.len());
    let mut index = 0;
    while index < tokens.len() {
        if tokens[index].text.eq_ignore_ascii_case("end") {
            let mut next = index + 1;
            while next < tokens.len()
                && tokens[next].is_whitespace()
                && !tokens[next].is_newline()
            {
                next += 1;
            }
            if next < tokens.len() && is_plsql_end_keyword(&tokens[next].text) {
                let mut token = Token::new(format!(
                    "END_{}",
                    tokens[next].text.to_uppercase()
                ));
                token.space_before = tokens[index].space_before;
                merged.push(token);
                index = next + 1;
                continue;
            }
        }
        if tokens[index].text.eq_ignore_ascii_case("exit") {
            let mut next = index + 1;
            while next < tokens.len()
                && tokens[next].is_whitespace()
                && !tokens[next].is_newline()
            {
                next += 1;
            }
            if next < tokens.len() && tokens[next].text.eq_ignore_ascii_case("when") {
                merged.push(tokens[index].clone());
                index = next + 1;
                continue;
            }
        }
        let mut token = tokens[index].clone();
        if token.is_whitespace() {
            token = Token::new(token.text);
        }
        merged.push(token);
        index += 1;
    }
    merged
}

fn is_plsql_end_keyword(token: &str) -> bool {
    ["if", "loop", "case", "while", "for"]
        .iter()
        .any(|keyword| token.eq_ignore_ascii_case(keyword))
}
