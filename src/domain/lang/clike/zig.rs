use crate::domain::context::AnalysisContext;
use crate::domain::lang::ReaderSpec;
use crate::lex::{Token, TokenKind};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["zig"],
    language_names: &["zig"],
    conditions: &[
        "if", "for", "while", "try", "catch", "and", "or", "orelse", "=>",
    ],
    tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

/// Matches Python `CodeReader.generate_tokens` + Zig multiline string `\\[^\r\n]*`.
fn tokenize(source: &str) -> Vec<Token> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut result = Vec::with_capacity(len / 4);
    let mut i = 0;

    while i < len {
        let b = bytes[i];

        // Block comment /* ... */
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = if i + 1 < len { i + 2 } else { len };
            result.push(Token::with_kind(&source[start..i], TokenKind::Comment));
            continue;
        }

        // Line comment // ...
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            let start = i;
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            result.push(Token::with_kind(&source[start..i], TokenKind::Comment));
            continue;
        }

        // Zig multiline string literal: \\[^\r\n]*
        if b == b'\\' && i + 1 < len && bytes[i + 1] == b'\\' {
            let start = i;
            i += 2;
            while i < len && bytes[i] != b'\r' && bytes[i] != b'\n' {
                i += 1;
            }
            result.push(Token::new(&source[start..i]));
            continue;
        }

        // Escaped newline \\\n
        if b == b'\\' && i + 1 < len && bytes[i + 1] == b'\n' {
            result.push(Token::new(&source[i..i + 2]));
            i += 2;
            continue;
        }

        // Newline
        if b == b'\n' {
            result.push(Token::newline());
            i += 1;
            continue;
        }

        // Horizontal whitespace
        if b == b' ' || b == b'\t' || b == b'\r' {
            let start = i;
            while i < len && (bytes[i] == b' ' || bytes[i] == b'\t' || bytes[i] == b'\r') {
                i += 1;
            }
            result.push(Token::with_kind(&source[start..i], TokenKind::Whitespace));
            continue;
        }

        // Quoted string or char literal
        if b == b'"' || b == b'\'' {
            let quote = b;
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                } else if bytes[i] == quote {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            result.push(Token::new(&source[start..i]));
            continue;
        }

        // Word (\w+): ASCII alphanumeric or underscore (and non-ASCII alphanumeric)
        if b.is_ascii_alphanumeric() || b == b'_' {
            let start = i;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            result.push(Token::new(&source[start..i]));
            continue;
        }

        // Multi-character symbols matching Python token_pattern.py exact precedence
        // (note '*' and '/' precede '*=' and '/=' in Python's combined_symbols).
        if let Some(sym_len) = match_combined_symbol(&bytes[i..]) {
            result.push(Token::new(&source[i..i + sym_len]));
            i += sym_len;
            continue;
        }

        let ch = source[i..].chars().next().expect("nonempty utf-8");
        let ch_len = ch.len_utf8();
        if ch.is_alphanumeric() {
            let start = i;
            i += ch_len;
            while i < len {
                let next = source[i..].chars().next().expect("valid utf-8");
                if next.is_alphanumeric() || next == '_' {
                    i += next.len_utf8();
                } else {
                    break;
                }
            }
            result.push(Token::new(&source[start..i]));
        } else if ch.is_whitespace() {
            result.push(Token::with_kind(
                &source[i..i + ch_len],
                TokenKind::Whitespace,
            ));
            i += ch_len;
        } else {
            result.push(Token::new(&source[i..i + ch_len]));
            i += ch_len;
        }
    }

    result
}

fn match_combined_symbol(rest: &[u8]) -> Option<usize> {
    if rest.len() >= 3 {
        match &rest[..3] {
            b"<<=" | b">>=" | b"===" | b"!==" | b"..." => return Some(3),
            _ => {}
        }
    }
    if rest.len() >= 2 {
        match &rest[..2] {
            b":=" | b"::" | b"**" | b"||" | b"&&" | b"==" | b"!=" | b"<=" | b">=" | b"->"
            | b"=>" | b"++" | b"--" | b"+=" | b"-=" | b"^=" | b"&=" | b"|=" => return Some(2),
            _ => {}
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum State {
    Global,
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
    context.discard_unclosed_function = true;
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
                    "fn" => {
                        context.push_new_function("");
                        stack.last_mut().expect("frame").state = State::FuncName;
                    }
                    "{" => {
                        stack.push(Frame::new(false));
                    }
                    "}" if stack.len() > 1 => {
                        let popped = stack.pop().expect("frame");
                        if popped.is_function {
                            context.end_of_function();
                            if let Some(parent) = stack.last_mut() {
                                parent.state = State::Global;
                            }
                        }
                    }
                    _ => {}
                }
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
