use super::common::{is_code, matching_delimiter, next_code};
use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_script, Token};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["r", "R"],
    language_names: &["r", "R"],
    conditions: &[
        "if", "else if", "for", "while", "repeat", "switch", "tryCatch", "try", "ifelse",
        "&&", "||", "&", "|",
    ],
    tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

struct PendingFunction {
    name: String,
    open: Option<usize>,
    close: Option<usize>,
    start_line: i64,
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut recent: Vec<String> = Vec::new();
    let mut pending: Option<PendingFunction> = None;
    let mut active_parameters: Option<(usize, usize)> = None;
    let mut r_active = false;
    let mut brace_depth = 0usize;
    let mut in_braced_function = false;
    let mut end_pending = false;

    for index in 0..tokens.len() {
        let token = tokens[index].clone();
        let significant = token.is_code() && !token.text.trim().is_empty();
        let mut start_name = None;
        if significant && token.text == "function" {
            let name = recover_name(&recent);
            let (open, close) = parameter_range(&tokens, index);
            pending = Some(PendingFunction {
                name: name.clone(),
                open,
                close,
                start_line: context.current_line,
            });
            start_name = Some(name);
        }
        if significant {
            recent.push(token.text.clone());
            if recent.len() > 10 {
                recent.remove(0);
            }
        }

        let finalize = end_pending && significant;
        let processed = context.process_token(token.clone());
        let actual_line = context.current_line;
        if finalize {
            context.pop_nesting();
            r_active = false;
            brace_depth = 0;
            in_braced_function = false;
            end_pending = false;
        }

        if let Some(name) = start_name {
            let declaration = pending.take().expect("pending R function");
            context.current_line = declaration.start_line;
            context.start_function(&name);
            context.current_line = actual_line;
            r_active = true;
            brace_depth = 0;
            in_braced_function = false;
            end_pending = false;
            active_parameters = declaration.open.zip(declaration.close);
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
            match processed.text.as_str() {
                "{" => {
                    if r_active && brace_depth == 0 {
                        in_braced_function = true;
                    }
                    brace_depth += 1;
                    context.add_bare_nesting();
                }
                "}" => {
                    if r_active && brace_depth > 0 {
                        context.pop_nesting();
                        brace_depth -= 1;
                        if brace_depth == 0 && in_braced_function {
                            end_pending = true;
                            in_braced_function = false;
                        }
                    } else {
                        context.pop_nesting();
                    }
                }
                _ => {}
            }
        }
    }
    if end_pending {
        context.pop_nesting();
    }
    Ok(())
}

fn recover_name(recent: &[String]) -> String {
    if recent.len() >= 2 && matches!(recent[recent.len() - 1].as_str(), "<-" | "=") {
        recent[recent.len() - 2].clone()
    } else {
        "(anonymous)".to_owned()
    }
}

fn parameter_range(tokens: &[Token], keyword: usize) -> (Option<usize>, Option<usize>) {
    let Some(open) = next_code(tokens, keyword + 1) else {
        return (None, None);
    };
    if tokens[open].text != "(" {
        return (None, None);
    }
    let Some(close) = matching_delimiter(tokens, open, "(", ")") else {
        return (None, None);
    };
    (Some(open), Some(close))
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
    let head = current
        .iter()
        .take_while(|token| token.as_str() != "=")
        .cloned()
        .collect::<Vec<_>>()
        .join(" ");
    let name = if head.len() >= 2 && head.starts_with('`') && head.ends_with('`') {
        head[1..head.len() - 1].to_owned()
    } else {
        head
    };
    context.parameter(&declaration, Some(&name));
    current.clear();
}

fn tokenize(source: &str) -> Vec<Token> {
    let tokens = tokenize_script(source);
    let mut result = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        if tokens[index].text == "<" && index + 1 < tokens.len() && tokens[index + 1].text == "-" {
            result.push(Token::new("<-"));
            index += 2;
            continue;
        }
        let mut token = tokens[index].clone();
        if token.is_whitespace() {
            token = Token::new(token.text);
        }
        result.push(token);
        index += 1;
    }
    result
}
