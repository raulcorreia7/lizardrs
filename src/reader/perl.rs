use super::common::{is_code, matching_delimiter, next_code};
use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_with_options, Token, TokenizeOptions};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["pl", "pm"],
    language_names: &["perl"],
    conditions: &[
        "if", "elsif", "unless", "while", "until", "for", "foreach", "when", "given", "default",
        "do", "&&", "||", "and", "or", "?", ":",
    ],
    tokenize,
    analyze,
};

struct PendingFunction {
    name: String,
    body_open: Option<usize>,
    start_line: i64,
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut pending: Option<PendingFunction> = None;
    let mut awaiting_body: Option<usize> = None;

    for index in 0..tokens.len() {
        let token = tokens[index].clone();
        if token.text == "sub" {
            pending = perl_function(&tokens, index, context.current_line);
        }

        let processed = context.process_token(token);
        let actual_line = context.current_line;
        if pending
            .as_ref()
            .is_some_and(|function| function.body_open == Some(index))
        {
            let function = pending.take().expect("pending Perl function");
            context.current_line = function.start_line;
            context.start_function(&function.name);
            context.current_line = actual_line;
            awaiting_body = function.body_open;
        }

        if let Some(processed) = processed {
            match processed.text.as_str() {
                "{" => {
                    if awaiting_body == Some(index) {
                        awaiting_body = None;
                    } else {
                        context.add_bare_nesting();
                    }
                }
                "}" => context.pop_nesting(),
                ";" => {
                    if let Some(function) = pending.take() {
                        if function.body_open.is_none() {
                            context.current_line = function.start_line;
                            context.start_function(&function.name);
                            context.current_line = actual_line;
                            context.pop_nesting();
                        }
                    }
                }
                _ => {}
            }
        }
    }
    Ok(())
}

fn perl_function(tokens: &[Token], keyword: usize, start_line: i64) -> Option<PendingFunction> {
    let name_index = next_code(tokens, keyword + 1)?;
    if !is_code(&tokens[name_index]) {
        return None;
    }
    let name = tokens[name_index].text.clone();
    let mut index = next_code(tokens, name_index + 1)?;
    if tokens[index].text == "(" {
        index = matching_delimiter(tokens, index, "(", ")")?;
        index = next_code(tokens, index + 1)?;
    }
    while tokens[index].text == ":" {
        index = next_code(tokens, index + 1)?;
        index = next_code(tokens, index + 1)?;
    }
    let body_open = match tokens[index].text.as_str() {
        "{" => Some(index),
        ";" => None,
        _ => return None,
    };
    Some(PendingFunction {
        name,
        body_open,
        start_line,
    })
}

fn tokenize(source: &str) -> Vec<Token> {
    tokenize_with_options(
        source,
        TokenizeOptions {
            c_comments: false,
            hash_comments: true,
            macros: false,
            triple_quotes: false,
            backtick_strings: false,
            ..TokenizeOptions::default()
        },
    )
}
