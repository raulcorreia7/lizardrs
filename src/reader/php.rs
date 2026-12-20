use super::brace::function_body_open;
use super::common::{is_code, matching_delimiter, next_code};
use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_with_options, Token, TokenizeOptions};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["php"],
    language_names: &["php"],
    conditions: &[
        "if", "elseif", "for", "foreach", "while", "catch", "match", "&&", "||", "case", "?",
    ],
    tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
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
        if token.text == "function" {
            pending = php_declaration(&tokens, index, context.current_line);
        }

        let processed = context.process_token(token);
        let actual_line = context.current_line;
        if pending.as_ref().is_some_and(|declaration| declaration.open == index) {
            let declaration = pending.take().expect("pending PHP function");
            context.current_line = declaration.start_line;
            context.start_function(&declaration.name);
            context.current_line = actual_line;
            for parameter in declaration.parameters {
                let stored = if context.current_function.full_parameters.is_empty() {
                    parameter.clone()
                } else {
                    format!(" {parameter}")
                };
                context.add_to_long_name(&format!(" {parameter}"));
                context.current_function.full_parameters.push(stored);
            }
            awaiting_body = Some(declaration.body_open);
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

fn php_declaration(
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
        parameters: php_parameters(&tokens[open + 1..close]),
        start_line,
    })
}

fn php_parameters(tokens: &[Token]) -> Vec<String> {
    let mut result = Vec::new();
    let mut current = Vec::new();
    let mut depth = 0usize;
    for token in tokens.iter().filter(|token| is_code(token)) {
        match token.text.as_str() {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth = depth.saturating_sub(1),
            "," if depth == 0 => {
                if !current.is_empty() {
                    result.push(current.join(" "));
                    current.clear();
                }
                continue;
            }
            _ => {}
        }
        current.push(token.text.clone());
    }
    if !current.is_empty() {
        result.push(current.join(" "));
    }
    result
}

fn tokenize(source: &str) -> Vec<Token> {
    let options = TokenizeOptions {
        hash_comments: true,
        macros: false,
        ..TokenizeOptions::default()
    };
    let mut result = Vec::new();
    let mut remaining = source;
    while let Some(open) = remaining.find("<?") {
        if open > 0 {
            result.push(Token::new(format!("\"{}\"", &remaining[..open])));
        }
        let after_open = &remaining[open + 2..];
        let code_start = after_open.strip_prefix("php").unwrap_or(after_open);
        let code_end = code_start.find("?>");
        let (code, after_close) = match code_end {
            Some(end) => (&code_start[..end], &code_start[end + 2..]),
            None => (code_start, ""),
        };
        result.extend(tokenize_with_options(code, options));
        if code_end.is_none() {
            remaining = "";
            break;
        }
        remaining = after_close;
    }
    if !remaining.is_empty() {
        result.push(Token::new(format!("\"{remaining}\"")));
    }
    result
}
