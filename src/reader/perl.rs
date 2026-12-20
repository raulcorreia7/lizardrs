use super::common::{is_code, matching_delimiter, next_code};
use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_perl, Token};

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
    let mut package_name: Option<String> = None;
    let mut package_pending = false;
    let mut paren_depth = 0_usize;

    for index in 0..tokens.len() {
        let token = tokens[index].clone();
        if token.text == "package" && context.current_function.name == "*global*" {
            package_pending = true;
        } else if package_pending && token.is_code() {
            package_name = Some(token.text.clone());
            package_pending = false;
        }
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
            start_perl_function(context, &function, &package_name);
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
                            start_perl_function(context, &function, &package_name);
                            context.current_line = actual_line;
                            context.pop_nesting();
                        }
                    }
                }
                "(" => paren_depth += 1,
                ")" => paren_depth = paren_depth.saturating_sub(1),
                "?" | ":" => {
                    if context.current_function.name != "*global*" && paren_depth == 0 {
                        context.add_condition(1);
                    }
                }
                _ => {}
            }
        }
    }
    Ok(())
}

fn start_perl_function(
    context: &mut AnalysisContext,
    function: &PendingFunction,
    package_name: &Option<String>,
) {
    let name = package_name.as_ref().map_or_else(
        || function.name.clone(),
        |package| format!("{package}::{}", function.name),
    );
    context.start_function_unqualified(&name);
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
    tokenize_perl(source)
}
