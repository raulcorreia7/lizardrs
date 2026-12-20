use crate::domain::context::AnalysisContext;
use crate::domain::lang::ReaderSpec;
use crate::lex::{Token, tokenize_c_like};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["sol"],
    language_names: &["solidity"],
    conditions: &["if", "for", "while", "&&", "||", "?"],
    tokenize: tokenize_c_like,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

#[derive(Clone, Debug, PartialEq, Eq)]
enum State {
    Global,
    TypeDef,
    AfterTypeName,
    SkipBraces {
        depth: usize,
    },
    FuncName,
    ExpectFuncDec,
    SkipTypeParams {
        open: &'static str,
        close: &'static str,
        depth: usize,
    },
    MemberFunc {
        depth: usize,
    },
    FuncDec {
        depth: usize,
    },
    ExpectFuncImpl,
    SpecialFunc(String),
}

struct Frame {
    state: State,
    is_function: bool,
    last_token: String,
}

impl Frame {
    fn new(is_function: bool) -> Self {
        Self {
            state: State::Global,
            is_function,
            last_token: String::new(),
        }
    }
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut stack = vec![Frame::new(false)];
    for token in tokens {
        let Some(processed) = context.process_token_ref(&token) else {
            continue;
        };
        let text = processed.text.as_str();
        step(&mut stack, text, context);
        if let Some(frame) = stack.last_mut() {
            frame.last_token.clear();
            frame.last_token.push_str(text);
        }
    }
    Ok(())
}

fn step(stack: &mut Vec<Frame>, token: &str, context: &mut AnalysisContext) {
    loop {
        let state = stack
            .last()
            .map(|frame| frame.state.clone())
            .unwrap_or(State::Global);
        match state {
            State::Global => {
                match token {
                    "function" => {
                        context.push_new_function("");
                        stack.last_mut().expect("frame").state = State::FuncName;
                    }
                    "type" => {
                        stack.last_mut().expect("frame").state = State::TypeDef;
                    }
                    "{" => {
                        stack.push(Frame::new(false));
                    }
                    "}" => {
                        if stack.len() > 1 {
                            let popped = stack.pop().expect("frame");
                            if popped.is_function {
                                context.end_of_function();
                                if let Some(parent) = stack.last_mut() {
                                    parent.state = State::Global;
                                }
                            }
                        }
                    }
                    "constructor" | "receive" | "fallback"
                        if context.current_function.name == "*global*" =>
                    {
                        stack.last_mut().expect("frame").state =
                            State::SpecialFunc(token.to_owned());
                    }
                    _ => {}
                }
                return;
            }
            State::SpecialFunc(name) => {
                if token == "(" {
                    context.push_new_function(&name);
                    stack.last_mut().expect("frame").state = State::FuncDec { depth: 0 };
                    continue;
                }
                stack.last_mut().expect("frame").state = State::Global;
                continue;
            }
            State::TypeDef => {
                stack.last_mut().expect("frame").state = State::AfterTypeName;
                return;
            }
            State::AfterTypeName => {
                stack.last_mut().expect("frame").state = match token {
                    "struct" | "interface" => State::SkipBraces { depth: 0 },
                    _ => State::Global,
                };
                return;
            }
            State::SkipBraces { mut depth } => {
                if token == "{" {
                    depth += 1;
                } else if token == "}" {
                    depth = depth.saturating_sub(1);
                }
                stack.last_mut().expect("frame").state = if depth == 0 {
                    State::Global
                } else {
                    State::SkipBraces { depth }
                };
                return;
            }
            State::FuncName => {
                if token == "`" {
                    return;
                }
                if token == "(" {
                    let nested = context
                        .stacked_functions
                        .last()
                        .is_some_and(|f| f.name != "*global*");
                    stack.last_mut().expect("frame").state = if nested {
                        State::FuncDec { depth: 0 }
                    } else {
                        State::MemberFunc { depth: 0 }
                    };
                    continue;
                }
                if token == "{" {
                    stack.last_mut().expect("frame").state = State::ExpectFuncImpl;
                    continue;
                }
                context.current_function.name.push_str(token);
                context.current_function.long_name.push_str(token);
                stack.last_mut().expect("frame").state = State::ExpectFuncDec;
                return;
            }
            State::ExpectFuncDec => {
                if token == "(" {
                    stack.last_mut().expect("frame").state = State::FuncDec { depth: 0 };
                    continue;
                }
                if token == "<" || token == "[" {
                    let (open, close) = if token == "<" { ("<", ">") } else { ("[", "]") };
                    stack.last_mut().expect("frame").state = State::SkipTypeParams {
                        open,
                        close,
                        depth: 0,
                    };
                    continue;
                }
                stack.last_mut().expect("frame").state = State::Global;
                return;
            }
            State::SkipTypeParams {
                open,
                close,
                mut depth,
            } => {
                if token == open {
                    depth += 1;
                } else if token == close {
                    depth = depth.saturating_sub(1);
                }
                stack.last_mut().expect("frame").state = if depth == 0 {
                    State::ExpectFuncDec
                } else {
                    State::SkipTypeParams { open, close, depth }
                };
                return;
            }
            State::MemberFunc { mut depth } => {
                if token == "(" {
                    depth += 1;
                } else if token == ")" {
                    depth = depth.saturating_sub(1);
                }
                context.add_to_long_name(token);
                stack.last_mut().expect("frame").state = if depth == 0 {
                    State::FuncName
                } else {
                    State::MemberFunc { depth }
                };
                return;
            }
            State::FuncDec { mut depth } => {
                if token == "(" {
                    depth += 1;
                } else if token == ")" {
                    depth = depth.saturating_sub(1);
                } else {
                    context.parameter(token, None);
                }
                stack.last_mut().expect("frame").state = if depth == 0 {
                    State::ExpectFuncImpl
                } else {
                    State::FuncDec { depth }
                };
                return;
            }
            State::ExpectFuncImpl => {
                if token == "{"
                    && stack
                        .last()
                        .is_some_and(|frame| frame.last_token != "interface")
                {
                    stack.push(Frame::new(true));
                }
                return;
            }
        }
    }
}
