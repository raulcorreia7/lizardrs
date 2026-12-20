use crate::domain::context::AnalysisContext;
use crate::domain::lang::ReaderSpec;
use crate::lex::{Token, TokenKind};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["st"],
    language_names: &["st"],
    conditions: &["if", "elsif", "for", "while", "repeat", "and", "or", "case"],
    tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: true,
    analyze,
};

fn tokenize(source: &str) -> Vec<Token> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut result = Vec::with_capacity(len / 4);
    let mut i = 0;

    while i < len {
        let b = bytes[i];

        // Block comment (* ... *)
        if b == b'(' && i + 1 < len && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b')') {
                i += 1;
            }
            i = if i + 1 < len { i + 2 } else { len };
            result.push(Token::with_kind(&source[start..i], TokenKind::Comment));
            continue;
        }

        // C-style block comment /* ... */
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

        // Line comment // ... (with \\\n continuations)
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            let start = i;
            i += 2;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len && bytes[i + 1] == b'\n' {
                    i += 2;
                } else if bytes[i] == b'\n' {
                    break;
                } else {
                    i += 1;
                }
            }
            result.push(Token::with_kind(&source[start..i], TokenKind::Comment));
            continue;
        }

        // Compiler pragma (#IF, #INCLUDE, etc.)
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

        // Case-insensitive "ELSE\s+IF"
        if (b == b'e' || b == b'E')
            && len - i >= 7
            && let Some(else_if_len) = match_else_if(&bytes[i..])
        {
            result.push(Token::new(&source[i..i + else_if_len]));
            i += else_if_len;
            continue;
        }

        if b.is_ascii_alphanumeric() || b == b'_' {
            let start = i;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &source[start..i];
            if word.len() > 4
                && word[..4].eq_ignore_ascii_case("END_")
                && !word.eq_ignore_ascii_case("END_VAR")
            {
                result.push(Token::new("END"));
            } else {
                result.push(Token::new(word));
            }
            continue;
        }

        if let Some(sym_len) = match_combined_symbol(&bytes[i..]) {
            result.push(Token::new(&source[i..i + sym_len]));
            i += sym_len;
            continue;
        }

        let ch = source[i..].chars().next().expect("valid utf-8");
        let ch_len = ch.len_utf8();
        if ch.is_whitespace() {
            result.push(Token::with_kind(
                &source[i..i + ch_len],
                TokenKind::Whitespace,
            ));
        } else {
            result.push(Token::new(&source[i..i + ch_len]));
        }
        i += ch_len;
    }

    result
}

fn match_else_if(rest: &[u8]) -> Option<usize> {
    if rest.len() < 7 || !rest[..4].eq_ignore_ascii_case(b"ELSE") {
        return None;
    }
    let mut k = 4;
    if !rest[k].is_ascii_whitespace() {
        return None;
    }
    while k < rest.len() && rest[k].is_ascii_whitespace() {
        k += 1;
    }
    if k + 2 <= rest.len()
        && rest[k..k + 2].eq_ignore_ascii_case(b"IF")
        && (k + 2 == rest.len() || !(rest[k + 2].is_ascii_alphanumeric() || rest[k + 2] == b'_'))
    {
        Some(k + 2)
    } else {
        None
    }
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Global,
    FunctionName,
    FunctionStart,
}

fn is_st_function_kw(token: &str) -> bool {
    token.eq_ignore_ascii_case("FUNCTION_BLOCK")
        || token.eq_ignore_ascii_case("FUNCTION")
        || token.eq_ignore_ascii_case("ACTION")
}

fn is_st_block_kw(token: &str) -> bool {
    token.eq_ignore_ascii_case("IF")
        || token.eq_ignore_ascii_case("FOR")
        || token.eq_ignore_ascii_case("WHILE")
        || token.eq_ignore_ascii_case("CASE")
        || token.eq_ignore_ascii_case("REPEAT")
}

fn preprocess_st_macro(token: &Token, context: &mut AnalysisContext) -> Option<Vec<Token>> {
    if token.kind != TokenKind::Preprocessor {
        return None;
    }
    let after_hash = token.text.strip_prefix('#')?.trim_start();
    let dir_end = after_hash
        .find(|c: char| !c.is_alphanumeric() && c != '_')
        .unwrap_or(after_hash.len());
    let directive = &after_hash[..dir_end];
    let rest = after_hash[dir_end..].trim_start();
    let mut emitted = Vec::new();
    if directive.eq_ignore_ascii_case("if")
        || directive.eq_ignore_ascii_case("ifdef")
        || directive.eq_ignore_ascii_case("ifndef")
        || directive.eq_ignore_ascii_case("elif")
    {
        context.add_condition(1);
    } else if directive.eq_ignore_ascii_case("include") {
        emitted.push(Token::new("#include"));
        emitted.push(Token::new(if rest.is_empty() { "\"\"" } else { rest }));
    }
    for _ in rest.lines().skip(1) {
        emitted.push(Token::newline());
    }
    Some(emitted)
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut state = State::Global;

    for raw in tokens {
        if let Some(macro_tokens) = preprocess_st_macro(&raw, context) {
            for mt in macro_tokens {
                step_st_token(mt, &mut state, context);
            }
            continue;
        }
        step_st_token(raw, &mut state, context);
    }
    Ok(())
}

fn step_st_token(token: Token, state: &mut State, context: &mut AnalysisContext) {
    let Some(processed) = context.process_token(token) else {
        return;
    };
    let text = processed.text.as_str();
    loop {
        match *state {
            State::Global => {
                if is_st_function_kw(text) && context.current_function.name == "*global*" {
                    *state = State::FunctionName;
                } else if is_st_block_kw(text) {
                    context.add_bare_nesting();
                } else if text == "END" {
                    context.pop_nesting();
                }
                return;
            }
            State::FunctionName => {
                context.try_new_function(text);
                context.confirm_new_function();
                *state = State::FunctionStart;
                return;
            }
            State::FunctionStart => {
                context.add_bare_nesting();
                *state = State::Global;
                continue;
            }
        }
    }
}
