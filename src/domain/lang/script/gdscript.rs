use crate::domain::context::AnalysisContext;
use crate::domain::lang::ReaderSpec;
use crate::lex::{Token, tokenize_script};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["gd"],
    language_names: &["GDScript"],
    conditions: &[
        "if", "elif", "for", "while", "catch", "do", "&&", "||", "and", "or", "case", "?",
    ],
    tokenize: tokenize_script,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Global,
    FuncName,
    FuncParams { depth: usize },
    AwaitColon,
    AwaitBody { decl_indent: usize },
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut state = State::Global;
    let mut indent_stack: Vec<(usize, bool)> = Vec::new();
    let mut at_line_start = true;
    let mut line_indent = 0usize;

    for token in tokens {
        if token.is_newline() {
            let _ = context.process_token_ref(&token);
            at_line_start = true;
            line_indent = 0;
            continue;
        }
        if token.is_whitespace() {
            if at_line_start {
                for b in token.text.bytes() {
                    line_indent += if b == b'\t' { 8 } else { 1 };
                }
            }
            let _ = context.process_token_ref(&token);
            continue;
        }
        if token.is_comment() {
            let _ = context.process_token_ref(&token);
            continue;
        }

        if at_line_start {
            at_line_start = false;
            if let State::AwaitBody { decl_indent } = state {
                if line_indent > decl_indent {
                    context.add_bare_nesting();
                    indent_stack.push((line_indent, true));
                    state = State::Global;
                } else {
                    context.pop_nesting();
                    state = State::Global;
                }
            }
            while let Some(&(body_indent, _)) = indent_stack.last() {
                if line_indent < body_indent {
                    indent_stack.pop();
                    context.pop_nesting();
                } else {
                    break;
                }
            }
        }

        let Some(processed) = context.process_token_ref(&token) else {
            continue;
        };
        let text = processed.text.as_str();

        match state {
            State::Global => {
                if text == "func" {
                    state = State::FuncName;
                }
            }
            State::FuncName => {
                if text == "(" {
                    context.push_new_function("(anonymous)");
                    context.current_function.defined_in_function = false;
                    context.add_to_long_name("(");
                    state = State::FuncParams { depth: 1 };
                } else {
                    context.push_new_function(text);
                    context.current_function.defined_in_function = false;
                    state = State::FuncParams { depth: 0 };
                }
            }
            State::FuncParams { mut depth } => {
                if text == "(" {
                    depth += 1;
                    if depth == 1 {
                        context.add_to_long_name("(");
                    } else {
                        context.parameter(text, None);
                    }
                    state = State::FuncParams { depth };
                } else if text == ")" {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        context.add_to_long_name(" )");
                        state = State::AwaitColon;
                    } else {
                        context.parameter(text, None);
                        state = State::FuncParams { depth };
                    }
                } else if depth == 0 && text == ":" {
                    state = State::AwaitBody {
                        decl_indent: line_indent,
                    };
                } else {
                    context.parameter(text, None);
                }
            }
            State::AwaitColon => {
                if text == ":" {
                    state = State::AwaitBody {
                        decl_indent: line_indent,
                    };
                }
            }
            State::AwaitBody { .. } => {
                // Single-line body on same line as colon
                context.add_bare_nesting();
                indent_stack.push((line_indent + 1, true));
                state = State::Global;
            }
        }
    }

    while indent_stack.pop().is_some() {
        context.pop_nesting();
    }
    Ok(())
}
