use crate::domain::context::AnalysisContext;
use crate::domain::lang::ReaderSpec;
use crate::lex::{Token, TokenKind};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["lua"],
    language_names: &["lua"],
    conditions: &[
        "if", "elseif", "until", "for", "while", "and", "or", "||", "&&", "?",
    ],
    tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

fn match_long_bracket(bytes: &[u8], start: usize) -> Option<usize> {
    if start >= bytes.len() || bytes[start] != b'[' {
        return None;
    }
    let mut k = start + 1;
    while k < bytes.len() && bytes[k] == b'=' {
        k += 1;
    }
    if k >= bytes.len() || bytes[k] != b'[' {
        return None;
    }
    let eq_count = k - (start + 1);
    let mut i = k + 1;
    while i < bytes.len() {
        if bytes[i] == b']' {
            let mut m = i + 1;
            let mut eq = 0;
            while m < bytes.len() && bytes[m] == b'=' && eq < eq_count {
                m += 1;
                eq += 1;
            }
            if eq == eq_count && m < bytes.len() && bytes[m] == b']' {
                return Some(m + 1);
            }
        }
        i += 1;
    }
    None
}

fn tokenize(source: &str) -> Vec<Token> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut result = Vec::with_capacity(len / 4);
    let mut i = 0;

    // Optional shebang `#!...` at start of file (after optional BOM already stripped).
    if len > 0 && bytes[0] == b'#' {
        while i < len && bytes[i] != b'\n' {
            i += 1;
        }
        result.push(Token::new(&source[0..i]));
    }

    while i < len {
        let b = bytes[i];

        // Lua comment: --[=[...]=] or --[^\n]*
        if b == b'-' && i + 1 < len && bytes[i + 1] == b'-' {
            let start = i;
            if let Some(end) = match_long_bracket(bytes, i + 2) {
                i = end;
            } else {
                i += 2;
                while i < len && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            result.push(Token::with_kind(&source[start..i], TokenKind::Comment));
            continue;
        }

        // Lua long bracket string [=[...]=]
        if b == b'['
            && let Some(end) = match_long_bracket(bytes, i)
        {
            result.push(Token::new(&source[i..end]));
            i = end;
            continue;
        }

        // Lua integer division `//` (not a comment in Lua!)
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            result.push(Token::new("//"));
            i += 2;
            continue;
        }

        // C-style block comment pattern from compiled_token_pattern (`/* ... */`)
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            let start = i;
            let mut j = i + 2;
            let mut closed = false;
            while j + 1 < len {
                if bytes[j] == b'*' && bytes[j + 1] == b'/' {
                    j += 2;
                    closed = true;
                    break;
                }
                j += 1;
            }
            if closed {
                result.push(Token::new(&source[start..j]));
                i = j;
                continue;
            }
        }

        if b == b'\\' && i + 1 < len && bytes[i + 1] == b'\n' {
            result.push(Token::new(&source[i..i + 2]));
            i += 2;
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

        if b == b'"' || b == b'\'' {
            let quote = b;
            let start = i;
            let mut j = i + 1;
            let mut closed = false;
            while j < len {
                if bytes[j] == b'\\' && j + 1 < len {
                    j += 2;
                } else if bytes[j] == quote {
                    j += 1;
                    closed = true;
                    break;
                } else {
                    j += 1;
                }
            }
            if closed {
                result.push(Token::new(&source[start..j]));
                i = j;
            } else {
                result.push(Token::new(&source[start..start + 1]));
                i = start + 1;
            }
            continue;
        }

        if b.is_ascii_alphanumeric() || b == b'_' {
            let start = i;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            result.push(Token::new(&source[start..i]));
            continue;
        }

        if let Some(sym_len) = match_combined_symbol(&bytes[i..]) {
            result.push(Token::new(&source[i..i + sym_len]));
            i += sym_len;
            continue;
        }

        let ch = source[i..].chars().next().expect("valid utf-8");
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

fn ends_value(token: &str) -> bool {
    const EXPR_KEYWORDS: &[&str] = &[
        "and", "or", "not", "then", "else", "elsif", "do", "begin", "ensure", "case", "when", "in",
        "if", "unless", "while", "until", "for",
    ];
    if EXPR_KEYWORDS.contains(&token) {
        return false;
    }
    let Some(end) = token.chars().last() else {
        return false;
    };
    end.is_alphanumeric()
        || matches!(end, '_' | ')' | ']' | '}' | '"' | '\'' | '`')
        || (token.len() > 1 && (matches!(end, '?' | '!' | '/') || matches!(token, ":*" | ":**")))
        || (token.starts_with('%') && token.len() > 2)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum State {
    Global,
    Assigning,
    ForWhile,
    IfModifier { br_count: usize },
    Def,
    AnonymousDef,
    DefContinue,
    DefClassMethod,
    DefParameters,
    EmbeddedDoc,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FrameKind {
    Block,
    Function,
    LoopHeaderFunction,
}

struct Frame {
    state: State,
    kind: FrameKind,
    probable_function_name: Option<String>,
    last_token: Option<String>,
}

impl Frame {
    fn new(kind: FrameKind) -> Self {
        Self {
            state: State::Global,
            kind,
            probable_function_name: None,
            last_token: None,
        }
    }
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut stack = vec![Frame::new(FrameKind::Block)];

    for token in tokens {
        let was_newline = context.newline;
        let Some(processed) = context.process_token_ref(&token) else {
            continue;
        };
        let text = processed.text.as_str();
        step(&mut stack, text, was_newline, context);
        if let Some(frame) = stack.last_mut() {
            frame.last_token = Some(text.to_owned());
        }
    }
    Ok(())
}

fn follows_value(frame: &Frame, was_newline: bool) -> bool {
    let Some(last) = frame.last_token.as_deref() else {
        return false;
    };
    if was_newline || last == ";" {
        return false;
    }
    ends_value(last)
}

fn pop_frame(stack: &mut Vec<Frame>, context: &mut AnalysisContext) {
    if stack.len() <= 1 {
        return;
    }
    let popped = stack.pop().expect("frame");
    match popped.kind {
        FrameKind::Block => {}
        FrameKind::Function => {
            context.end_of_function();
            if let Some(parent) = stack.last_mut() {
                parent.state = State::Global;
            }
        }
        FrameKind::LoopHeaderFunction => {
            context.end_of_function();
            // LoopHeaderFunction itself pops back to the enclosing ForWhile loop header!
            if stack.len() > 1 {
                let _ = stack.pop();
            }
        }
    }
}

fn step(stack: &mut Vec<Frame>, token: &str, was_newline: bool, context: &mut AnalysisContext) {
    loop {
        let state = stack
            .last()
            .map(|f| f.state.clone())
            .unwrap_or(State::Global);
        match state {
            State::EmbeddedDoc => {
                if token == "=end" {
                    pop_frame(stack, context);
                }
                return;
            }
            State::Global => {
                if token == "=" {
                    stack.last_mut().expect("frame").state = State::Assigning;
                    return;
                }
                stack.last_mut().expect("frame").probable_function_name = Some(token.to_owned());
                match token {
                    "end" | "}" => pop_frame(stack, context),
                    "function" => {
                        stack.last_mut().expect("frame").state = State::Def;
                    }
                    "do" | "{" | "${" => {
                        if stack.last().and_then(|f| f.last_token.as_deref()) != Some(".") {
                            stack.push(Frame::new(FrameKind::Block));
                        }
                    }
                    "while" | "for" => {
                        let fv = follows_value(stack.last().expect("frame"), was_newline);
                        if !fv {
                            stack.last_mut().expect("frame").state = State::ForWhile;
                        }
                    }
                    "if" => {
                        let fv = follows_value(stack.last().expect("frame"), was_newline);
                        if fv {
                            stack.last_mut().expect("frame").state =
                                State::IfModifier { br_count: 0 };
                        } else {
                            stack.push(Frame::new(FrameKind::Block));
                        }
                    }
                    "=begin" => {
                        let mut f = Frame::new(FrameKind::Block);
                        f.state = State::EmbeddedDoc;
                        stack.push(f);
                    }
                    _ => {}
                }
                return;
            }
            State::Assigning => {
                if token == "function" {
                    stack.last_mut().expect("frame").state = State::AnonymousDef;
                    return;
                }
                stack.last_mut().expect("frame").state = State::Global;
                continue;
            }
            State::ForWhile => {
                if token == "do" {
                    stack.last_mut().expect("frame").state = State::Global;
                    stack.push(Frame::new(FrameKind::Block));
                } else if token == "function" {
                    let frame = stack.last().expect("frame");
                    let name = if frame.last_token.as_deref() == Some("=") {
                        frame.probable_function_name.clone()
                    } else {
                        None
                    };
                    let mut child = Frame::new(FrameKind::Block);
                    child.state = if name.is_some() {
                        State::AnonymousDef
                    } else {
                        State::Def
                    };
                    child.probable_function_name = name;
                    stack.push(child);
                } else if token == "=" {
                    let frame = stack.last_mut().expect("frame");
                    frame.probable_function_name = frame.last_token.clone();
                }
                return;
            }
            State::IfModifier { mut br_count } => {
                let is_nl =
                    was_newline || stack.last().and_then(|f| f.last_token.as_deref()) == Some(";");
                if is_nl || (token == "}" && br_count == 0) {
                    stack.last_mut().expect("frame").state = State::Global;
                    continue;
                } else if token == "then" {
                    stack.last_mut().expect("frame").state = State::Global;
                    stack.push(Frame::new(FrameKind::Block));
                } else if token == "{" || token == "${" {
                    br_count += 1;
                    stack.last_mut().expect("frame").state = State::IfModifier { br_count };
                } else if token == "}" {
                    br_count = br_count.saturating_sub(1);
                    stack.last_mut().expect("frame").state = State::IfModifier { br_count };
                }
                return;
            }
            State::AnonymousDef => {
                if token != "(" {
                    stack.last_mut().expect("frame").state = State::Def;
                    continue;
                }
                let name = stack
                    .last()
                    .and_then(|f| f.probable_function_name.clone())
                    .unwrap_or_else(|| "(anonymous)".to_owned());
                context.push_new_function(&name);
                stack.last_mut().expect("frame").state = State::DefParameters;
                return;
            }
            State::Def => {
                if token == "(" {
                    context.push_new_function("(anonymous)");
                    stack.last_mut().expect("frame").state = State::DefParameters;
                    return;
                }
                context.push_new_function(token);
                stack.last_mut().expect("frame").state = State::DefContinue;
                return;
            }
            State::DefContinue => {
                if token == "." {
                    context.current_function.name.push_str(token);
                    context.current_function.long_name.push_str(token);
                    stack.last_mut().expect("frame").state = State::DefClassMethod;
                    return;
                }
                if token == "(" {
                    stack.last_mut().expect("frame").state = State::DefParameters;
                    return;
                }
                // Enter body and re-dispatch current token!
                let parent_is_loop_header =
                    stack.len() >= 2 && matches!(stack[stack.len() - 2].state, State::ForWhile);
                let kind = if parent_is_loop_header {
                    FrameKind::LoopHeaderFunction
                } else {
                    FrameKind::Function
                };
                stack.push(Frame::new(kind));
                continue;
            }
            State::DefClassMethod => {
                context.current_function.name.push_str(token);
                context.current_function.long_name.push_str(token);
                stack.last_mut().expect("frame").state = State::DefContinue;
                return;
            }
            State::DefParameters => {
                if token != ")" {
                    context.parameter(token, None);
                    return;
                }
                context.add_to_long_name(" )");
                let parent_is_loop_header =
                    stack.len() >= 2 && matches!(stack[stack.len() - 2].state, State::ForWhile);
                let kind = if parent_is_loop_header {
                    FrameKind::LoopHeaderFunction
                } else {
                    FrameKind::Function
                };
                stack.push(Frame::new(kind));
                return;
            }
        }
    }
}
