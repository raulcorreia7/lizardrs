use super::common::{is_code, matching_delimiter, next_code};
use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_c_like, Token};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["twig"],
    language_names: &["twig"],
    conditions: &["if", "elseif", "else", "for", "and", "or"],
    tokenize,
    analyze,
};

struct PendingFunction {
    name: String,
    name_index: usize,
    parameters: Vec<String>,
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut pending: Option<PendingFunction> = None;
    let mut finish_at_semicolon = false;

    for index in 0..tokens.len() {
        let token = tokens[index].clone();
        if matches!(token.text.as_str(), "macro" | "block") {
            if let Some(name_index) = next_code(&tokens, index + 1) {
                if is_code(&tokens[name_index]) {
                    let open = next_code(&tokens, name_index + 1);
                    let parameters = if open.is_some_and(|open| tokens[open].text == "(") {
                        let open = open.expect("Twig parameter open");
                        let close = matching_delimiter(&tokens, open, "(", ")");
                        close.map(|close| {
                            tokens[open + 1..close]
                                .iter()
                                .filter(|token| is_code(token))
                                .map(|token| token.text.clone())
                                .collect()
                        })
                        .unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                    pending = Some(PendingFunction {
                        name: tokens[name_index].text.clone(),
                        name_index,
                        parameters,
                    });
                }
            }
        }
        if matches!(token.text.as_str(), "endmacro" | "endblock") {
            finish_at_semicolon = true;
        }

        let processed = context.process_token(token.clone());
        if pending.as_ref().is_some_and(|function| function.name_index == index) {
            let function = pending.take().expect("pending Twig function");
            context.start_function(&function.name);
            for parameter in function.parameters {
                context.parameter(&parameter, None);
            }
        }

        if let Some(processed) = processed {
            if processed.text == ";" && finish_at_semicolon {
                context.pop_nesting();
                finish_at_semicolon = false;
            }
        }
    }
    Ok(())
}

fn tokenize(source: &str) -> Vec<Token> {
    let mut result = Vec::new();
    let mut position = 0;
    while position < source.len() {
        let output = source[position..].find("{{");
        let statement = source[position..].find("{%");
        let (start, kind) = match (output, statement) {
            (Some(output), Some(statement)) if output < statement => (position + output, "output"),
            (Some(_), Some(statement)) => (position + statement, "statement"),
            (Some(output), None) => (position + output, "output"),
            (None, Some(statement)) => (position + statement, "statement"),
            (None, None) => {
                emit_text(&source[position..], &mut result);
                break;
            }
        };
        emit_text(&source[position..start], &mut result);
        let (open, close) = if kind == "output" { ("{{", "}}") } else { ("{%", "%}") };
        let content_start = start + open.len();
        let Some(relative_end) = source[content_start..].find(close) else {
            emit_text(&source[start..], &mut result);
            break;
        };
        let content_end = content_start + relative_end;
        result.push(Token::new(open));
        result.extend(tokenize_c_like(&source[content_start..content_end]));
        result.push(Token::new(";"));
        position = content_end + close.len();
    }
    result
}

fn emit_text(text: &str, result: &mut Vec<Token>) {
    for raw in text.split_inclusive('\n') {
        let (content, ending) = if let Some(content) = raw.strip_suffix("\r\n") {
            (content, "\r\n")
        } else if let Some(content) = raw.strip_suffix('\n') {
            (content, "\n")
        } else if let Some(content) = raw.strip_suffix('\r') {
            (content, "\r")
        } else {
            (raw, "")
        };
        let trimmed = content.trim();
        if !trimmed.is_empty() {
            result.push(Token::new(format!("\"{trimmed}\"")));
        }
        if !ending.is_empty() {
            result.extend(tokenize_c_like(ending));
        }
    }
}
