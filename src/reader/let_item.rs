use super::common::is_code;
use crate::analysis::AnalysisContext;
use crate::token::{tokenize_c_like, Token};

pub(crate) fn analyze(
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
    unit_is_parameter: bool,
) -> Result<(), String> {
    let mut awaiting_name = false;
    let mut in_parameters = false;
    let mut has_parameters = false;
    let mut at_line_start = true;
    let mut indentation = 0usize;
    let mut line_indentation = 0usize;
    let mut bracket_depth = 0usize;
    let mut previous_line = 1i64;

    for index in 0..tokens.len() {
        let token = tokens[index].clone();
        if token.is_newline() {
            let _ = context.process_token(token);
            at_line_start = true;
            indentation = 0;
            continue;
        }
        if at_line_start && token.is_whitespace() {
            indentation += whitespace_width(&token.text);
            let _ = context.process_token(token);
            continue;
        }

        if at_line_start {
            line_indentation = indentation;
            at_line_start = false;
        }
        let heading = is_code(&token)
            && token.text == "let"
            && line_indentation == 0
            && bracket_depth == 0;
        let heading_new_line = heading && context.newline;
        let previous_token_line = previous_line;

        if heading {
            let _ = context.process_token(token.clone());
            start_item(context, heading_new_line, previous_token_line);
            awaiting_name = true;
            in_parameters = false;
            has_parameters = false;
            previous_line = context.current_line;
            continue;
        }

        let processed = context.process_token(token.clone());
        previous_line = context.current_line;
        if processed.is_none() {
            continue;
        }

        if awaiting_name && is_code(&token) && !token.text.trim().is_empty() {
            context.current_function.name = token.text.clone();
            context.current_function.long_name = token.text.clone();
            awaiting_name = false;
            in_parameters = true;
        } else if in_parameters {
            if token.text == "=" {
                in_parameters = false;
            } else if token.text == "()" {
                if unit_is_parameter {
                    context.parameter("()", None);
                } else {
                    context.add_to_long_name(" ()");
                }
                has_parameters = true;
            } else if is_code(&token) && !token.text.trim().is_empty() {
                if has_parameters {
                    context.parameter(",", None);
                }
                context.parameter(&token.text, None);
                has_parameters = true;
            }
        }

        match token.text.as_str() {
            "(" | "[" | "{" => bracket_depth += 1,
            ")" | "]" | "}" => bracket_depth = bracket_depth.saturating_sub(1),
            _ => {}
        }
    }
    if context.current_function.name != "*global*" {
        context.end_of_function();
    }
    Ok(())
}

fn start_item(context: &mut AnalysisContext, heading_new_line: bool, previous_line: i64) {
    if context.current_function.name != "*global*" {
        context.current_function.token_count -= 1;
        if heading_new_line {
            context.current_function.nloc -= 1;
        }
        context.current_function.end_line = previous_line;
        context.pop_nesting();
    }
    context.start_function("");
}

fn whitespace_width(text: &str) -> usize {
    text.chars()
        .map(|character| if character == '\t' { 8 } else { 1 })
        .sum()
}

pub(crate) fn tokenize(source: &str) -> Vec<Token> {
    let tokens = tokenize_c_like(source);
    let mut result = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        if tokens[index].text == "(" && index + 1 < tokens.len() && tokens[index + 1].text == ")" {
            result.push(Token::new("()"));
            index += 2;
        } else {
            result.push(tokens[index].clone());
            index += 1;
        }
    }
    result
}
