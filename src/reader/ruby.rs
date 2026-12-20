use super::common::{is_code, matching_delimiter, next_code, previous_code};
use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_ruby, Token};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["rb"],
    language_names: &["ruby"],
    conditions: &[
        "if", "unless", "elsif", "elseif", "while", "until", "for", "when", "ensure",
        "&&", "||", "and", "or", "rescue", "?",
    ],
    tokenize: tokenize_ruby,
    analyze,
};

struct PendingMethod {
    name: String,
    name_index: usize,
    parameters: Vec<String>,
    has_parentheses: bool,
    start_line: i64,
}

#[derive(Clone, Copy)]
enum RSpecState {
    Idle,
    AwaitDescription,
    Example(usize),
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut pending: Option<PendingMethod> = None;
    let mut rspec_state = RSpecState::Idle;
    let mut last_code: Option<String> = None;

    for index in 0..tokens.len() {
        let token = tokens[index].clone();
        if token.text == "def" {
            pending = ruby_method(&tokens, index, context.current_line);
        }

        let starts_line = context.newline
            || previous_code(&tokens, index).is_some_and(|previous| tokens[previous].text == ";");
        let token_starts_line = context.newline;
        let processed = context.process_token(token.clone());
        let actual_line = context.current_line;
        if processed.is_some()
            && pending.as_ref().is_some_and(|method| method.name_index == index)
        {
            let method = pending.take().expect("pending Ruby method");
            context.current_line = method.start_line;
            context.start_function_unqualified(&method.name);
            context.current_line = actual_line;
            if method.has_parentheses {
                for parameter in method.parameters {
                    context.parameter(&parameter, None);
                }
                context.add_to_long_name(" )");
            }
        }

        let mut skip_structure = false;
        match rspec_state {
            RSpecState::AwaitDescription => {
                if token.is_code() {
                    if rspec_description_start(&token)
                        && !(token_starts_line && !token.text.contains('\n'))
                    {
                        if matches!(token.text.as_str(), "do" | "{") {
                            let name = last_code.clone().unwrap_or_else(|| "it".to_owned());
                            context.start_function_unqualified(&name);
                            rspec_state = RSpecState::Idle;
                            skip_structure = true;
                        } else {
                            rspec_state = RSpecState::Example(0);
                        }
                    } else {
                        rspec_state = RSpecState::Idle;
                    }
                }
            }
            RSpecState::Example(braces) => {
                if matches!(token.text.as_str(), "do" | "{") {
                    let name = last_code.clone().unwrap_or_else(|| "it".to_owned());
                    context.start_function_unqualified(&name);
                    rspec_state = RSpecState::Idle;
                    skip_structure = true;
                } else if token.text == "${" {
                    rspec_state = RSpecState::Example(braces + 1);
                    skip_structure = true;
                } else if token.text == "}" {
                    if braces > 0 {
                        rspec_state = RSpecState::Example(braces - 1);
                        skip_structure = true;
                    } else {
                        rspec_state = RSpecState::Idle;
                    }
                } else {
                    skip_structure = true;
                }
            }
            RSpecState::Idle => {
                let block_start = last_code
                    .as_deref()
                    .is_some_and(|last| matches!(last, "{" | "do"));
                if token.text == "it"
                    && !token.member_name
                    && (starts_line || last_code.is_none() || block_start)
                {
                    rspec_state = RSpecState::AwaitDescription;
                }
            }
        }

        if let Some(processed) = processed {
            if !processed.member_name && !skip_structure {
                match processed.text.as_str() {
                    "if" | "unless" | "while" | "until" | "for" | "case" | "begin" => {
                        if starts_line {
                            context.add_bare_nesting();
                        }
                    }
                    "do" => context.add_bare_nesting(),
                    "end" | "}" => context.pop_nesting(),
                    "{" | "${" => context.add_bare_nesting(),
                    _ => {}
                }
            }
        }
        if token.is_code() && !token.text.trim().is_empty() {
            last_code = Some(token.text.clone());
        }
    }
    Ok(())
}

fn rspec_description_start(token: &Token) -> bool {
    if !token.is_code() {
        return false;
    }
    matches!(token.text.as_str(), "do" | "{" | "(")
        || token.text.starts_with('"')
        || token.text.starts_with('\'')
        || token.text.starts_with(':')
        || (token.text.starts_with('%') && token.text.len() > 2)
}

fn ruby_method(tokens: &[Token], keyword: usize, start_line: i64) -> Option<PendingMethod> {
    let name_index = next_code(tokens, keyword + 1)?;
    if !is_code(&tokens[name_index]) {
        return None;
    }
    let mut name = tokens[name_index].text.clone();
    let mut last_name_index = name_index;
    if tokens[name_index].text != "[" {
        while let Some(dot) = next_code(tokens, last_name_index + 1) {
            if tokens[dot].text != "." {
                break;
            }
            let Some(part) = next_code(tokens, dot + 1) else {
                break;
            };
            name.push('.');
            name.push_str(&tokens[part].text);
            last_name_index = part;
        }
    }
    let after_name = next_code(tokens, last_name_index + 1);
    let (parameters, has_parentheses) = if after_name.is_some_and(|index| {
        tokens[index].text == "(" && ruby_parameters_on_same_line(tokens, last_name_index, index)
    }) {
        let open = after_name.expect("Ruby parameter open");
        let close = matching_delimiter(tokens, open, "(", ")")?;
        (
            tokens[open + 1..close]
                .iter()
                .filter(|token| is_code(token))
                .map(|token| token.text.clone())
                .collect(),
            true,
        )
    } else {
        (Vec::new(), false)
    };
    Some(PendingMethod {
        name,
        name_index,
        parameters,
        has_parentheses,
        start_line,
    })
}

fn ruby_parameters_on_same_line(tokens: &[Token], name: usize, open: usize) -> bool {
    !tokens[name + 1..open].iter().any(|token| {
        token.is_newline() || token.newline_count() > 0 || token.text == ";"
    })
}
