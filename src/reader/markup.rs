use super::common::is_code;
use super::javascript;
use crate::analysis::AnalysisContext;
use crate::model::FunctionInfo;
use crate::token::{tokenize_c_like, Token};

pub(crate) fn tokenize(source: &str) -> Vec<Token> {
    let mut result = Vec::new();
    let mut position = 0;
    while let Some(relative_start) = source[position..].find("<script") {
        let start = position + relative_start;
        emit_markup_newlines(&source[position..start], &mut result);
        let Some(tag_end) = source[start..].find('>') else {
            emit_markup_newlines(&source[start..], &mut result);
            break;
        };
        let code_start = start + tag_end + 1;
        result.push(Token::new("<script>"));
        let Some(relative_end) = source[code_start..].find("</script>") else {
            result.extend(tokenize_c_like(&source[code_start..]));
            position = source.len();
            break;
        };
        let code_end = code_start + relative_end;
        result.extend(tokenize_c_like(&source[code_start..code_end]));
        result.push(Token::new("</script>"));
        position = code_end + "</script>".len();
    }
    if position < source.len() {
        emit_markup_newlines(&source[position..], &mut result);
    }
    result
}

pub(crate) fn analyze(
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
    svelte: bool,
) -> Result<(), String> {
    let mut script: Option<Vec<Token>> = None;
    for token in tokens {
        if token.text == "<script>" {
            script = Some(Vec::new());
            continue;
        }
        if token.text == "</script>" {
            if let Some(tokens) = script.take() {
                let first_function = context.fileinfo.function_list.len();
                let component_tokens = svelte.then(|| component_token_count(&tokens));
                javascript::analyze("script", tokens, context)?;
                if let Some(token_count) = component_tokens {
                    add_component(context, first_function, token_count);
                }
            }
            continue;
        }
        if let Some(script) = script.as_mut() {
            script.push(token);
        } else {
            let _ = context.process_token(token);
        }
    }
    if let Some(tokens) = script.take() {
        javascript::analyze("script", tokens, context)?;
    }
    Ok(())
}

fn component_token_count(tokens: &[Token]) -> usize {
    let mut count = 0;
    for token in tokens {
        if !is_code(token) || token.text.trim().is_empty() {
            continue;
        }
        count += 1;
        if token.text == "(" {
            break;
        }
    }
    count.max(1)
}

fn add_component(context: &mut AnalysisContext, first_function: usize, token_count: usize) {
    let functions = &context.fileinfo.function_list[first_function..];
    let Some(first) = functions.first() else {
        return;
    };
    let last = functions.last().expect("nonempty function slice");
    let mut component = FunctionInfo::new(
        "(component)",
        context.fileinfo.filename.clone(),
        first.start_line,
    );
    component.nloc = 1;
    component.token_count = token_count as i64;
    component.end_line = last.end_line;
    context.fileinfo.function_list.push(component);
}

fn emit_markup_newlines(text: &str, result: &mut Vec<Token>) {
    for ending in text.split_inclusive('\n') {
        if ending.ends_with('\n') {
            result.extend(tokenize_c_like("\n"));
        } else if ending.ends_with('\r') {
            result.extend(tokenize_c_like("\r"));
        }
    }
}
