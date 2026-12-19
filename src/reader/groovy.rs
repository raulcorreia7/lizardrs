use super::brace::function_body_open;
use super::common::{is_code, matching_delimiter, next_code, parameter_tokens};
use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_c_like, Token};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["groovy", "gvy", "gy", "gsh", "gradle"],
    language_names: &["groovy"],
    conditions: &["if", "for", "while", "do", "switch", "case", "catch", "&&", "||", "?", "?:"],
    tokenize: tokenize_c_like,
    analyze,
};

struct PendingFunction {
    name: String,
    open: usize,
    body_open: usize,
    parameters: Vec<String>,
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
        if token.text == "def" {
            pending = groovy_function(&tokens, index, context.current_line);
        }

        let processed = context.process_token(token);
        let actual_line = context.current_line;
        if pending.as_ref().is_some_and(|function| function.open == index) {
            let function = pending.take().expect("pending Groovy function");
            context.current_line = function.start_line;
            context.start_function(&function.name);
            context.current_line = actual_line;
            for parameter in function.parameters {
                context.parameter(&parameter, None);
            }
            awaiting_body = Some(function.body_open);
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
                ";" => pending = None,
                _ => {}
            }
        }
    }
    Ok(())
}

fn groovy_function(
    tokens: &[Token],
    keyword: usize,
    start_line: i64,
) -> Option<PendingFunction> {
    let name_index = next_code(tokens, keyword + 1)?;
    if !is_code(&tokens[name_index]) || tokens[name_index].text == "(" {
        return None;
    }
    let name = tokens[name_index].text.clone();
    let open = next_code(tokens, name_index + 1)?;
    if tokens[open].text != "(" {
        return None;
    }
    let close = matching_delimiter(tokens, open, "(", ")")?;
    let body_open = function_body_open(tokens, close)?;
    Some(PendingFunction {
        name,
        open,
        body_open,
        parameters: parameter_tokens(&tokens[open + 1..close]),
        start_line,
    })
}
