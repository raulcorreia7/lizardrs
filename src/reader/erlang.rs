use super::common::{is_code, matching_delimiter, next_code};
use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_c_like, Token};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["erl", "hrl", "es", "escript"],
    language_names: &["erlang"],
    conditions: &[
        "if", "catch", "when", "and", "or", "not", "andalso", "orelse", "case", "?",
    ],
    tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

struct Declaration {
    open: usize,
    close: usize,
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut declaration: Option<Declaration> = None;
    let mut awaiting_arrow = false;
    let mut arrow_dash = false;
    let mut in_body = false;
    let mut pseudo_active = false;
    let mut pseudo_call_depth = 0usize;

    for index in 0..tokens.len() {
        let token = tokens[index].clone();
        let mut starts_function = false;
        if !in_body && !pseudo_active && declaration.is_none() && is_identifier(&token.text) {
            if let Some(decl) = erlang_declaration(&tokens, index) {
                declaration = Some(decl);
                starts_function = true;
            }
        }

        let processed = context.process_token(token.clone());
        if starts_function {
            context.start_function(&token.text);
        }

        if let Some(decl) = declaration.as_ref() {
            if index == decl.open {
                context.add_to_long_name("(");
                for parameter in tokens[decl.open + 1..decl.close]
                    .iter()
                    .filter(|token| is_code(token))
                {
                    context.parameter(&parameter.text, None);
                }
            } else if index == decl.close {
                context.add_to_long_name(" )");
                awaiting_arrow = true;
            }
        }

        if awaiting_arrow && processed.as_ref().is_some_and(|token| token.text == "-") {
            arrow_dash = true;
        } else if arrow_dash && processed.as_ref().is_some_and(|token| token.text == ">") {
            arrow_dash = false;
            awaiting_arrow = false;
            in_body = true;
            declaration = None;
        }

        if in_body && !pseudo_active && is_identifier(&token.text) && token.text != "end" {
            context.start_function(&token.text);
            context.current_function.name = token.text.clone();
            context.current_function.long_name = token.text.clone();
            pseudo_active = true;
            pseudo_call_depth = 0;
        } else if pseudo_active {
            if let Some(processed) = processed.as_ref() {
                if pseudo_call_depth > 0 {
                    match processed.text.as_str() {
                        "(" => pseudo_call_depth += 1,
                        ")" => pseudo_call_depth = pseudo_call_depth.saturating_sub(1),
                        _ => {}
                    }
                } else {
                    match processed.text.as_str() {
                        "(" => pseudo_call_depth = 1,
                        "." => {
                            abandon_pseudo(context, true);
                            pseudo_active = false;
                            in_body = false;
                            continue;
                        }
                        _ => {
                            abandon_pseudo(context, false);
                            pseudo_active = false;
                            continue;
                        }
                    }
                }
            }
        }

        if in_body && !pseudo_active && processed.as_ref().is_some_and(|token| token.text == ".") {
            context.pop_nesting();
            in_body = false;
        }
    }
    Ok(())
}

fn erlang_declaration(tokens: &[Token], name: usize) -> Option<Declaration> {
    if !is_code(&tokens[name]) {
        return None;
    }
    let open = next_code(tokens, name + 1)?;
    if tokens[open].text != "(" {
        return None;
    }
    let close = matching_delimiter(tokens, open, "(", ")")?;
    let dash = next_code(tokens, close + 1)?;
    if tokens[dash].text != "-" {
        return None;
    }
    let arrow = next_code(tokens, dash + 1)?;
    if tokens[arrow].text != ">" {
        return None;
    }
    Some(Declaration { open, close })
}

fn abandon_pseudo(context: &mut AnalysisContext, finalize_parent: bool) {
    let increment = context.current_function.cyclomatic_complexity - 1;
    context.nesting_stack.pop();
    let parent = context
        .stacked_functions
        .pop()
        .unwrap_or_else(|| context.global_pseudo_function.clone());
    context.current_function = parent;
    context.add_condition(increment);
    if finalize_parent {
        context.pop_nesting();
    }
}

fn is_identifier(token: &str) -> bool {
    let mut characters = token.chars();
    characters
        .next()
        .is_some_and(|character| character.is_alphabetic() || character == '_')
        && characters.all(|character| character.is_alphanumeric() || character == '_')
}

fn tokenize(source: &str) -> Vec<Token> {
    let mut result = Vec::new();
    for token in tokenize_c_like(source) {
        if token.text == "->" {
            result.push(Token::new("-"));
            result.push(Token::new(">"));
        } else if token.text.chars().next().is_some_and(|character| character.is_ascii_digit())
            && token.text.ends_with('.')
        {
            result.push(Token::new(token.text.trim_end_matches('.')));
            result.push(Token::new("."));
        } else {
            result.push(token);
        }
    }
    result
}
