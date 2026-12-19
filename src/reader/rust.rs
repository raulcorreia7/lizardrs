use super::common::{code_token_count, is_code, matching_delimiter, next_code, parameter_tokens};
use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_rust, Token};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["rs"],
    language_names: &["rust"],
    conditions: &["if", "for", "while", "loop", "catch", "where", "&&", "||", "?"],
    tokenize: tokenize_rust,
    analyze,
};

struct PendingFunction {
    name: String,
    parameters: Vec<String>,
    start_line: i64,
    start_index: usize,
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut pending: Option<PendingFunction> = None;
    let mut index = 0;
    while index < tokens.len() {
        let token = tokens[index].clone();
        if token.text == "fn" {
            if let Some(name_index) = next_code(&tokens, index + 1) {
                if is_code(&tokens[name_index]) && tokens[name_index].text != "(" {
                    let name = tokens[name_index].text.clone();
                    if let Some(open) = next_code(&tokens, name_index + 1) {
                        if tokens[open].text == "(" {
                            if let Some(close) = matching_delimiter(&tokens, open, "(", ")") {
                                if function_body_open(&tokens, close).is_some() {
                                    pending = Some(PendingFunction {
                                        name,
                                        parameters: parameter_tokens(&tokens[open + 1..close]),
                                        start_line: context.current_line,
                                        start_index: index,
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }

        if let Some(processed) = context.process_token(token) {
            match processed.text.as_str() {
                "{" => {
                    if let Some(declaration) = pending.take() {
                        let declaration_tokens = code_token_count(
                            &tokens[declaration.start_index..=index],
                        );
                        let actual_line = context.current_line;
                        context.current_line = declaration.start_line;
                        context.start_function(&declaration.name);
                        context.set_declaration_token_count(declaration_tokens);
                        context.current_line = actual_line;
                        for parameter in declaration.parameters {
                            context.parameter(&parameter, None);
                        }
                    } else {
                        context.add_bare_nesting();
                    }
                }
                "}" => context.pop_nesting(),
                ";" => pending = None,
                _ => {}
            }
        }
        index += 1;
    }
    Ok(())
}

fn function_body_open(tokens: &[Token], close: usize) -> Option<usize> {
    let mut index = next_code(tokens, close + 1)?;
    let mut parentheses = 0usize;
    let mut brackets = 0usize;
    let mut angles = 0usize;
    while index < tokens.len() {
        if !is_code(&tokens[index]) {
            index += 1;
            continue;
        }
        match tokens[index].text.as_str() {
            "{" if parentheses == 0 && brackets == 0 && angles == 0 => return Some(index),
            ";" | "}" => return None,
            "(" => parentheses += 1,
            ")" => parentheses = parentheses.saturating_sub(1),
            "[" => brackets += 1,
            "]" => brackets = brackets.saturating_sub(1),
            "<" => angles += 1,
            ">" => angles = angles.saturating_sub(1),
            _ => {}
        }
        index += 1;
    }
    None
}
