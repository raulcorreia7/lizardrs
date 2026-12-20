use super::common::{is_code, matching_delimiter, next_code, previous_code};
use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_ruby, Token};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["rb"],
    language_names: &["ruby"],
    conditions: &[
        "if", "unless", "elsif", "elseif", "elif", "while", "until", "for", "case", "when",
        "&&", "||", "and", "or", "rescue",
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

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut pending: Option<PendingMethod> = None;

    for index in 0..tokens.len() {
        let token = tokens[index].clone();
        if token.text == "def" {
            pending = ruby_method(&tokens, index, context.current_line);
        }

        let starts_line = context.newline
            || previous_code(&tokens, index).is_some_and(|previous| tokens[previous].text == ";");
        let processed = context.process_token(token);
        let actual_line = context.current_line;
        if pending.as_ref().is_some_and(|method| method.name_index == index) {
            let method = pending.take().expect("pending Ruby method");
            context.current_line = method.start_line;
            context.start_function(&method.name);
            context.current_line = actual_line;
            if method.has_parentheses {
                for parameter in method.parameters {
                    context.parameter(&parameter, None);
                }
                context.add_to_long_name(" )");
            }
        }

        if let Some(processed) = processed {
            if processed.member_name {
                continue;
            }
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
    Ok(())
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
