use super::common::{is_code, next_code};
use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_c_like, Token};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["st"],
    language_names: &["st"],
    conditions: &[
        "if", "IF", "elsif", "ELSIF", "for", "FOR", "while", "WHILE", "repeat", "REPEAT",
        "and", "or", "AND", "OR", "case", "CASE",
    ],
    tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut pending_name: Option<(usize, String, i64)> = None;

    for index in 0..tokens.len() {
        let token = tokens[index].clone();
        if is_function_keyword(&token.text) {
            if let Some(name_index) = next_code(&tokens, index + 1) {
                if is_code(&tokens[name_index]) {
                    pending_name = Some((
                        name_index,
                        tokens[name_index].text.clone(),
                        context.current_line,
                    ));
                }
            }
        }

        let processed = context.process_token(token);
        let actual_line = context.current_line;
        if pending_name.as_ref().is_some_and(|(name_index, _, _)| *name_index == index) {
            let (name_index, name, start_line) = pending_name.take().expect("pending ST function");
            let _ = name_index;
            context.current_line = start_line;
            context.start_function(&name);
            context.current_line = actual_line;
        }

        if let Some(processed) = processed {
            let upper = processed.text.to_uppercase();
            if matches!(upper.as_str(), "IF" | "FOR" | "WHILE" | "CASE" | "REPEAT") {
                context.add_bare_nesting();
            } else if upper == "END" {
                context.pop_nesting();
            }
        }
    }
    Ok(())
}

fn is_function_keyword(token: &str) -> bool {
    ["FUNCTION", "FUNCTION_BLOCK", "ACTION"]
        .iter()
        .any(|keyword| token.eq_ignore_ascii_case(keyword))
}

fn tokenize(source: &str) -> Vec<Token> {
    tokenize_c_like(source)
        .into_iter()
        .map(|mut token| {
            let upper = token.text.to_uppercase();
            if upper.starts_with("END_") && upper != "END_VAR" {
                token.text = "END".to_owned();
            }
            token
        })
        .collect()
}
