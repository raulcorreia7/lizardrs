use crate::domain::context::AnalysisContext;
use crate::domain::lang::ReaderSpec;
use crate::lex::{Token, TokenKind};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["erl", "hrl", "es", "escript"],
    language_names: &["erlang"],
    conditions: &[
        "if", "catch", "when", "and", "or", "not", "andalso", "orelse", "case", "?",
    ],
    tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

/// Matches Pygments' Erlang lexer stream as normalized by `pygments_fragments.py`:
/// `%...` comments, `'...'` quoted atoms, `"..."` strings, leading `_` separated from
/// variables (`_Tree` -> `_`, `Tree`), and single-char punctuation (`-`, `>`, etc.).
fn tokenize(source: &str) -> Vec<Token> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut result = Vec::with_capacity(len / 4);
    let mut i = 0;

    while i < len {
        let b = bytes[i];

        // Erlang line comment: %... until newline
        if b == b'%' {
            let start = i;
            i += 1;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            result.push(Token::with_kind(&source[start..i], TokenKind::Comment));
            continue;
        }

        if b == b'\n' {
            result.push(Token::newline());
            i += 1;
            continue;
        }

        if b == b' ' || b == b'\t' || b == b'\r' {
            let start = i;
            while i < len && (bytes[i] == b' ' || bytes[i] == b'\t' || bytes[i] == b'\r') {
                i += 1;
            }
            result.push(Token::with_kind(&source[start..i], TokenKind::Whitespace));
            continue;
        }

        // Character literal ($x or $\x)
        if b == b'$' && i + 1 < len {
            let start = i;
            i += 1;
            if bytes[i] == b'\\' && i + 1 < len {
                i += 2;
            } else {
                let ch = source[i..].chars().next().expect("valid utf-8");
                i += ch.len_utf8();
            }
            result.push(Token::new(&source[start..i]));
            continue;
        }

        // Quoted atom '...' or string "..."
        if b == b'\'' || b == b'"' {
            let quote = b;
            let start = i;
            i += 1;
            let mut closed = false;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                } else if bytes[i] == quote {
                    i += 1;
                    closed = true;
                    break;
                } else if bytes[i] == b'\n' && quote == b'\'' {
                    break;
                } else {
                    i += 1;
                }
            }
            if closed || quote == b'"' {
                result.push(Token::new(&source[start..i]));
            } else {
                result.push(Token::new(&source[start..start + 1]));
                i = start + 1;
            }
            continue;
        }

        // Erlang record syntax: #record or #record.field (single token in Pygments Erlang).
        if b == b'#' && i + 1 < len && (bytes[i + 1].is_ascii_alphabetic() || bytes[i + 1] == b'_')
        {
            let start = i;
            i += 1;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'@')
            {
                i += 1;
            }
            if i + 1 < len
                && bytes[i] == b'.'
                && (bytes[i + 1].is_ascii_alphabetic() || bytes[i + 1] == b'_')
            {
                i += 1;
                while i < len
                    && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'@')
                {
                    i += 1;
                }
            }
            result.push(Token::new(&source[start..i]));
            continue;
        }

        // Leading `_` followed by identifier is emitted as `_` + identifier in Pygments Erlang.
        if b == b'_' {
            result.push(Token::new("_"));
            i += 1;
            continue;
        }

        // Word / identifier / number
        if b.is_ascii_alphabetic() {
            let start = i;
            i += 1;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'@')
            {
                i += 1;
            }
            result.push(Token::new(&source[start..i]));
            continue;
        }

        if b.is_ascii_digit() {
            let start = i;
            i += 1;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'#') {
                i += 1;
            }
            result.push(Token::new(&source[start..i]));
            continue;
        }

        // Two-char Erlang operators Pygments keeps together (note `->` is separate `-` `>`)
        if i + 1 < len {
            let pair = &bytes[i..i + 2];
            if matches!(
                pair,
                b"=="
                    | b"/="
                    | b"=<"
                    | b">="
                    | b"++"
                    | b"--"
                    | b"<<"
                    | b">>"
                    | b"||"
                    | b":="
                    | b"=>"
            ) {
                // Check 3-char `=/=` and `=:=`
                if i + 2 < len && matches!(&bytes[i..i + 3], b"=/=" | b"=:=") {
                    result.push(Token::new(&source[i..i + 3]));
                    i += 3;
                    continue;
                }
                result.push(Token::new(&source[i..i + 2]));
                i += 2;
                continue;
            }
        }
        if i + 2 < len && matches!(&bytes[i..i + 3], b"=/=" | b"=:=") {
            result.push(Token::new(&source[i..i + 3]));
            i += 3;
            continue;
        }

        let ch = source[i..].chars().next().expect("valid utf-8");
        let ch_len = ch.len_utf8();
        result.push(Token::new(&source[i..i + ch_len]));
        i += ch_len;
    }

    result
}

fn is_erlang_func_name(token: &str) -> bool {
    let bytes = token.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    if bytes[0].is_ascii_alphabetic() {
        return bytes
            .iter()
            .all(|&b| b.is_ascii_alphanumeric() || b == b'_');
    }
    if bytes[0] == b'\'' && bytes.len() >= 2 && *bytes.last().unwrap() == b'\'' {
        return true;
    }
    false
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Global,
    AfterName,
    Params { lbr: usize, rbr: usize },
    EndOfParams,
    NestedEnd,
}

struct Frame {
    state: State,
    punctuated: bool,
    is_function: bool,
}

impl Frame {
    fn new(is_function: bool) -> Self {
        Self {
            state: State::Global,
            punctuated: false,
            is_function,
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
        step(&mut stack, processed.text.as_str(), context);
    }
    Ok(())
}

fn func_match_failed(stack: &mut Vec<Frame>, token: &str, context: &mut AnalysisContext) {
    let curr_ccn = (context.current_function.cyclomatic_complexity - 1).max(0);
    if let Some(enclosing) = context.stacked_functions.pop() {
        context.current_function = enclosing;
    } else {
        context.current_function = context.global_pseudo_function.clone();
    }
    context.add_condition(curr_ccn);
    if let Some(frame) = stack.last_mut() {
        frame.punctuated = false;
        frame.state = State::Global;
    }
    step(stack, token, context);
}

fn return_frame(stack: &mut Vec<Frame>, context: &mut AnalysisContext) {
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

fn step(stack: &mut Vec<Frame>, token: &str, context: &mut AnalysisContext) {
    let state = stack.last().map(|f| f.state).unwrap_or(State::Global);
    match state {
        State::Global => {
            if token == "-" {
                stack.last_mut().expect("frame").punctuated = true;
            } else if is_erlang_func_name(token) && !stack.last().expect("frame").punctuated {
                context.push_new_function(token);
                stack.last_mut().expect("frame").state = State::AfterName;
            } else if token == "end" {
                stack.last_mut().expect("frame").state = State::NestedEnd;
            } else if token == "." || token == ";" {
                return_frame(stack, context);
            } else {
                stack.last_mut().expect("frame").punctuated = false;
            }
        }
        State::AfterName => {
            if token == "(" {
                context.add_to_long_name("(");
                stack.last_mut().expect("frame").state = State::Params { lbr: 1, rbr: 0 };
            } else {
                func_match_failed(stack, token, context);
            }
        }
        State::Params { mut lbr, mut rbr } => {
            if token == ")" {
                rbr += 1;
                if lbr == rbr {
                    context.add_to_long_name(" )");
                    let frame = stack.last_mut().expect("frame");
                    frame.state = State::EndOfParams;
                    frame.punctuated = false;
                    return;
                }
            }
            if token == "(" {
                lbr += 1;
            }
            context.parameter(token, None);
            stack.last_mut().expect("frame").state = State::Params { lbr, rbr };
        }
        State::EndOfParams => {
            if token == "-" {
                stack.last_mut().expect("frame").punctuated = true;
            } else if token == ">" && stack.last().expect("frame").punctuated {
                if context.stacked_functions.len() <= 1 || context.current_function.name == "fun" {
                    stack.last_mut().expect("frame").punctuated = false;
                    stack.push(Frame::new(true));
                }
            } else {
                func_match_failed(stack, token, context);
            }
        }
        State::NestedEnd => {
            if (token == "." || token == ",")
                && context.stacked_functions.len() > 1
                && context
                    .stacked_functions
                    .last()
                    .is_some_and(|f| f.name == "fun")
            {
                return_frame(stack, context);
                return;
            }
            stack.last_mut().expect("frame").state = State::Global;
        }
    }
}
