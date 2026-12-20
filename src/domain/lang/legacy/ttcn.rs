use crate::domain::context::AnalysisContext;
use crate::domain::lang::ReaderSpec;
use crate::lex::{Token, TokenKind};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["ttcn", "ttcnpp"],
    language_names: &["ttcn", "ttcn3"],
    conditions: &[
        "if",
        "for",
        "while",
        "altstep",
        "alt",
        "interleave",
        "goto",
        "and",
        "or",
        "xor",
        "case",
    ],
    tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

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

        // Preprocessor macro line (#...)
        if b == b'#' {
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len && bytes[i + 1] == b'\n' {
                    i += 2;
                } else if bytes[i] == b'\n' {
                    break;
                } else {
                    i += 1;
                }
            }
            result.push(Token::with_kind(&source[start..i], TokenKind::Preprocessor));
            continue;
        }

        // TTCN special tokens: @deterministic, @fuzzy, @lazy, @index, @>, <@, ..
        if let Some(special_len) = match_ttcn_special(&bytes[i..]) {
            result.push(Token::new(&source[i..i + special_len]));
            i += special_len;
            continue;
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

fn match_ttcn_special(rest: &[u8]) -> Option<usize> {
    for kw in [
        b"@deterministic".as_slice(),
        b"@fuzzy".as_slice(),
        b"@index".as_slice(),
        b"@lazy".as_slice(),
    ] {
        if rest.starts_with(kw) {
            return Some(kw.len());
        }
    }
    if rest.len() >= 2 && matches!(&rest[..2], b".." | b"<@" | b"@>") {
        return Some(2);
    }
    None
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Global,
    Function,
    Dec { depth: usize },
    DecToImp,
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut state = State::Global;
    for token in tokens {
        let Some(processed) = context.process_token_ref(&token) else {
            continue;
        };
        let text = processed.text.as_str();

        // Parallel CLikeNestingStackStates (runs before TTCNStates in Python TTCNReader).
        match text {
            "{" => context.add_bare_nesting(),
            "}" => context.pop_nesting(),
            _ => {}
        }

        // TTCNStates state machine.
        loop {
            match state {
                State::Global => {
                    match text {
                        "testcase" => {
                            restart_new_function(context, "__testcase__");
                            state = State::Function;
                        }
                        "function" | "altstep" => {
                            restart_new_function(context, "");
                            state = State::Function;
                        }
                        "control" => {
                            restart_new_function(context, "__control__");
                            state = State::DecToImp;
                        }
                        _ => {}
                    }
                    break;
                }
                State::Function => {
                    if text.chars().next().is_some_and(char::is_alphabetic) {
                        context.current_function.name.push_str(text);
                        context.current_function.long_name.push_str(text);
                        break;
                    }
                    if text == "(" {
                        state = State::Dec { depth: 0 };
                        continue;
                    }
                    if text == "@deterministic" {
                        context.add_to_long_name("@deterministic ");
                        break;
                    }
                    state = State::Global;
                    break;
                }
                State::Dec { mut depth } => {
                    if text == "(" {
                        depth += 1;
                        if depth == 1 {
                            context.add_to_long_name("(");
                        } else {
                            context.parameter(text, None);
                        }
                    } else if text == ")" {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            context.add_to_long_name(")");
                            state = State::DecToImp;
                            break;
                        }
                        context.parameter(text, None);
                    } else {
                        context.parameter(text, None);
                    }
                    state = State::Dec { depth };
                    break;
                }
                State::DecToImp => {
                    if text == "{" {
                        // Body started: CLikeNestingStackStates already pushed Nesting::Function
                        // (Wait: if `{` was processed above BEFORE confirm_new_function, promote now!)
                        if context.pending_function
                            && let Some(last) = context.nesting_stack.last_mut()
                            && matches!(last, crate::domain::context::Nesting::Bare)
                        {
                            *last = crate::domain::context::Nesting::Function(
                                context.current_function.name.clone(),
                            );
                            context.pending_function = false;
                        }
                        state = State::Global;
                    } else {
                        context.add_to_long_name(&format!(" {text}"));
                    }
                    break;
                }
            }
        }
    }
    Ok(())
}

fn restart_new_function(context: &mut AnalysisContext, name: &str) {
    context.try_new_function(name);
    context.confirm_new_function();
}
