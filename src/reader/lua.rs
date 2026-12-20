use super::common::{is_code, matching_delimiter, next_code};
use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_with_options, Token, TokenizeOptions};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["lua"],
    language_names: &["lua"],
    conditions: &["if", "elseif", "for", "while", "and", "or"],
    tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

struct PendingFunction {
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
    let mut pending: Option<PendingFunction> = None;

    for index in 0..tokens.len() {
        let token = tokens[index].clone();
        if token.text == "function" {
            pending = lua_function(&tokens, index, context.current_line);
        }

        let starts_line = context.newline;
        let processed = context.process_token(token);
        let actual_line = context.current_line;
        if pending.as_ref().is_some_and(|function| function.name_index == index) {
            let function = pending.take().expect("pending Lua function");
            context.current_line = function.start_line;
            context.start_function(&function.name);
            context.current_line = actual_line;
            if function.has_parentheses {
                for parameter in function.parameters {
                    context.parameter(&parameter, None);
                }
                context.add_to_long_name(" )");
            }
        }

        if let Some(processed) = processed {
            match processed.text.as_str() {
                "if" | "for" | "while" => {
                    if starts_line {
                        context.add_bare_nesting();
                    }
                }
                "do" => context.add_bare_nesting(),
                "end" => context.pop_nesting(),
                _ => {}
            }
        }
    }
    Ok(())
}

fn lua_function(
    tokens: &[Token],
    keyword: usize,
    start_line: i64,
) -> Option<PendingFunction> {
    let name_index = next_code(tokens, keyword + 1)?;
    if !is_code(&tokens[name_index]) || tokens[name_index].text == "(" {
        return None;
    }
    let name = tokens[name_index].text.clone();
    let after_name = next_code(tokens, name_index + 1);
    let (parameters, has_parentheses) = if after_name.is_some_and(|index| tokens[index].text == "(") {
        let open = after_name.expect("Lua parameter open");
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
    Some(PendingFunction {
        name,
        name_index,
        parameters,
        has_parentheses,
        start_line,
    })
}

fn tokenize(source: &str) -> Vec<Token> {
    tokenize_with_options(
        source,
        TokenizeOptions {
            c_comments: false,
            hash_comments: false,
            macros: false,
            triple_quotes: false,
            backtick_strings: false,
            ..TokenizeOptions::default()
        },
    )
}
