use crate::domain::context::AnalysisContext;
use crate::domain::lang::ReaderSpec;
use crate::domain::lang::let_item::fold_into_enclosing_function;
use crate::lex::{Token, TokenKind};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["rs"],
    language_names: &["rust"],
    conditions: &[
        "if", "for", "while", "loop", "catch", "where", "&&", "||", "?",
    ],
    tokenize: tokenize_rust,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

const CLOSURE_OPENERS: &[&str] = &[
    "(", "[", "{", ",", ";", ":", "=", "=>", "->", "&&", "||", "|", "move", "async", "return",
];

const SUBJECT_BLOCK_KEYWORDS: &[&str] = &["unsafe", "else", "loop", "async", "move", "const", "!"];
const SUBJECT_KEYWORDS_BEFORE_BLOCK: &[&str] = &["if", "while", "for", "match"];

fn is_non_ascii_ident_char(ch: char) -> bool {
    !ch.is_ascii() && !ch.is_whitespace() && !matches!(ch, '\u{200e}' | '\u{200f}')
}

fn is_rust_ident_start(ch: char) -> bool {
    ch.is_ascii_alphabetic() || ch == '_' || is_non_ascii_ident_char(ch)
}

fn is_rust_ident_continue(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_' || is_non_ascii_ident_char(ch)
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn is_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && chars.all(|c| c.is_alphanumeric() || c == '_')
}

// =========================================================================
// Nested block comment flattening (exact mirror of rust.py:_flatten_nested_comments)
// =========================================================================

fn match_raw_string_opener(source: &str, pos: usize) -> Option<(usize, usize)> {
    // Matches [bc]?r(#*)" at `pos`. Returns (after_open_quote, hash_count).
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut i = pos;
    if i < len && matches!(bytes[i], b'b' | b'c') {
        i += 1;
    }
    if i >= len || bytes[i] != b'r' {
        return None;
    }
    i += 1;
    let hash_start = i;
    while i < len && bytes[i] == b'#' {
        i += 1;
    }
    let hashes = i - hash_start;
    if i < len && bytes[i] == b'"' {
        Some((i + 1, hashes))
    } else {
        None
    }
}

fn match_char_literal(rest: &str) -> Option<usize> {
    let bytes = rest.as_bytes();
    if bytes.len() < 3 || bytes[0] != b'\'' {
        return None;
    }
    if bytes[1] == b'\\' {
        if bytes.len() >= 5
            && bytes[2] == b'x'
            && bytes[3].is_ascii_hexdigit()
            && bytes[4].is_ascii_hexdigit()
            && bytes.get(5) == Some(&b'\'')
        {
            return Some(6);
        }
        if bytes.len() >= 6 && bytes[2] == b'u' && bytes[3] == b'{' {
            let mut j = 4;
            while j < bytes.len() && bytes[j].is_ascii_hexdigit() {
                j += 1;
            }
            if j > 4 && bytes.get(j) == Some(&b'}') && bytes.get(j + 1) == Some(&b'\'') {
                return Some(j + 2);
            }
        }
        if let Some(esc) = rest[2..].chars().next()
            && esc != '\n'
        {
            let after = 2 + esc.len_utf8();
            if rest.as_bytes().get(after) == Some(&b'\'') {
                return Some(after + 1);
            }
        }
        return None;
    }
    if bytes[1] == b'\'' || bytes[1] == b'\n' {
        return None;
    }
    let ch = rest[1..].chars().next()?;
    let after = 1 + ch.len_utf8();
    if rest.as_bytes().get(after) == Some(&b'\'') {
        Some(after + 1)
    } else {
        None
    }
}

fn flatten_nested_comments(source: &str) -> String {
    if !source.contains("/*") {
        return source.to_owned();
    }
    let mut out = String::with_capacity(source.len());
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            let end = source[i..].find('\n').map_or(len, |rel| i + rel);
            out.push_str(&source[i..end]);
            i = end;
            continue;
        }
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            let mut depth = 1_usize;
            let mut j = i + 2;
            while j < len && depth > 0 {
                if j + 1 < len && bytes[j] == b'/' && bytes[j + 1] == b'*' {
                    depth += 1;
                    j += 2;
                } else if j + 1 < len && bytes[j] == b'*' && bytes[j + 1] == b'/' {
                    depth -= 1;
                    j += 2;
                } else {
                    j += 1;
                }
            }
            if depth > 0 {
                out.push_str(&source[i..]);
                break;
            }
            let inner = &source[i + 2..j - 2];
            out.push_str("/*");
            out.push_str(&inner.replace("*/", "* /"));
            out.push_str("*/");
            i = j;
            continue;
        }
        if bytes[i] == b'"' {
            let mut j = i + 1;
            while j < len && bytes[j] != b'"' {
                j += if bytes[j] == b'\\' { 2 } else { 1 };
            }
            let end = (j + 1).min(len);
            out.push_str(&source[i..end]);
            i = end;
            continue;
        }
        if matches!(bytes[i], b'b' | b'c' | b'r') {
            let prev_ok = i == 0
                || source[..i]
                    .chars()
                    .next_back()
                    .is_some_and(|c| !is_word_char(c));
            if prev_ok && let Some((body_start, hashes)) = match_raw_string_opener(source, i) {
                let close = format!("\"{}", "#".repeat(hashes));
                let end = source[body_start..]
                    .find(&close)
                    .map_or(len, |rel| body_start + rel + close.len());
                out.push_str(&source[i..end]);
                i = end;
                continue;
            }
        }
        if bytes[i] == b'\''
            && let Some(clen) = match_char_literal(&source[i..])
        {
            out.push_str(&source[i..i + clen]);
            i += clen;
            continue;
        }
        let ch = source[i..].chars().next().expect("valid char");
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

// =========================================================================
// Rust Tokenizer (raw strings, raw idents, lifetimes, char literals, interpolations)
// =========================================================================

fn match_rust_raw_string(source: &str, pos: usize) -> Option<usize> {
    // Reject prefixes within names and suffixes:
    // (?<![A-Za-z0-9_'"#])(?<!_NON_ASCII_IDENTIFIER_CHAR)
    if pos > 0
        && let Some(prev) = source[..pos].chars().next_back()
        && (prev.is_ascii_alphanumeric()
            || matches!(prev, '_' | '\'' | '"' | '#')
            || is_non_ascii_ident_char(prev))
    {
        return None;
    }
    let (body_start, hashes) = match_raw_string_opener(source, pos)?;
    if hashes > 255 {
        return None;
    }
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut j = body_start;
    let mut close_end = None;
    while j < len {
        if bytes[j] == b'"' {
            let mut h = 0;
            while h < hashes && j + 1 + h < len && bytes[j + 1 + h] == b'#' {
                h += 1;
            }
            if h == hashes {
                close_end = Some(j + 1 + hashes);
                break;
            }
        }
        j += 1;
    }
    let mut end = close_end?;
    // Optional literal suffix: (?:[A-Za-z_]|non_ascii_ident)(?:[A-Za-z_0-9]|non_ascii_ident)*
    if let Some(ch) = source[end..].chars().next()
        && is_rust_ident_start(ch)
    {
        end += ch.len_utf8();
        while let Some(next) = source[end..].chars().next() {
            if is_rust_ident_continue(next) {
                end += next.len_utf8();
            } else {
                break;
            }
        }
    }
    Some(end)
}

fn match_interpolation(rest: &str) -> Option<usize> {
    // #[^\S\n]*(?!(?:b|c)?r#*")(?:\(|r#\w+|[^\W\d]\w*)
    if !rest.starts_with('#') {
        return None;
    }
    let mut i = 1;
    while let Some(ch) = rest[i..].chars().next() {
        if ch.is_whitespace() && ch != '\n' {
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    let tail = &rest[i..];
    // Negative lookahead (?!(?:b|c)?r#*")
    if match_raw_string_opener(tail, 0).is_some() {
        return None;
    }
    if tail.starts_with('(') {
        return Some(i + 1);
    }
    if let Some(after_raw) = tail.strip_prefix("r#") {
        let mut j = 0;
        for ch in after_raw.chars() {
            if is_word_char(ch) {
                j += ch.len_utf8();
            } else {
                break;
            }
        }
        if j > 0 {
            return Some(i + 2 + j);
        }
    }
    let mut chars = tail.chars();
    let first = chars.next()?;
    if first.is_alphabetic() || first == '_' {
        let mut j = first.len_utf8();
        for ch in chars {
            if is_word_char(ch) {
                j += ch.len_utf8();
            } else {
                break;
            }
        }
        return Some(i + j);
    }
    None
}

fn is_full_interpolation(text: &str) -> bool {
    match_interpolation(text) == Some(text.len())
}

fn scan_rust_word_end(s: &str, mut j: usize) -> usize {
    let bytes = s.as_bytes();
    while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
        j += 1;
    }
    if j < bytes.len() && bytes[j] >= 0x80 {
        while let Some(ch) = s[j..].chars().next() {
            if is_word_char(ch) {
                j += ch.len_utf8();
            } else {
                break;
            }
        }
    }
    j
}

#[inline]
fn scan_rust_multi_op(bytes: &[u8], i: usize) -> Option<usize> {
    let len = bytes.len();
    let b = bytes[i];
    if i + 1 >= len {
        return None;
    }
    let n1 = bytes[i + 1];
    let n2 = bytes.get(i + 2).copied().unwrap_or(0);
    match b {
        b'=' => match n1 {
            b'=' if n2 == b'=' => Some(3),
            b'=' | b'>' => Some(2),
            _ => None,
        },
        b'!' => match n1 {
            b'=' if n2 == b'=' => Some(3),
            b'=' => Some(2),
            _ => None,
        },
        b'>' => match n1 {
            b'>' if n2 == b'>' => Some(3),
            b'=' => Some(2),
            _ => None,
        },
        b'.' => match n1 {
            b'.' if n2 == b'.' || n2 == b'=' => Some(3),
            b'.' | b'*' => Some(2),
            _ => None,
        },
        b'-' => match n1 {
            b'>' if n2 == b'*' => Some(3),
            b'>' | b'=' | b'-' => Some(2),
            _ => None,
        },
        b'&' if matches!(n1, b'&' | b'=') => Some(2),
        b'|' if matches!(n1, b'|' | b'=') => Some(2),
        b'<' if n1 == b'=' => Some(2),
        b':' if n1 == b':' => Some(2),
        b'+' if matches!(n1, b'+' | b'=') => Some(2),
        b'*' | b'/' | b'%' | b'^' if n1 == b'=' => Some(2),
        _ => None,
    }
}

/// Shared zero-allocation single-pass Rust byte scanner driving both `tokenize_rust` and
/// `analyze_direct` with identical lexical semantics.
fn scan_rust_source<F>(source: &str, mut emit: F)
where
    F: FnMut(TokenKind, &str, bool),
{
    let flat_owned;
    let src: &str = if source.contains("/*") {
        flat_owned = flatten_nested_comments(source);
        flat_owned.as_str()
    } else {
        source
    };
    let bytes = src.as_bytes();
    let len = bytes.len();
    let has_raw_strings = src.contains("r\"") || src.contains("r#");
    let mut i = 0;

    while i < len {
        let b = bytes[i];
        if b == b'\n' {
            emit(TokenKind::Newline, "\n", false);
            i += 1;
            continue;
        }
        if b == b' ' || b == b'\t' || b == 0x0b || b == 0x0c {
            let start = i;
            i += 1;
            while i < len && matches!(bytes[i], b' ' | b'\t' | 0x0b | 0x0c) {
                i += 1;
            }
            emit(TokenKind::Whitespace, &src[start..i], false);
            continue;
        }
        if b == b'\r' {
            if i + 1 < len && bytes[i + 1] == b'\n' {
                emit(TokenKind::Newline, "\n", false);
                i += 2;
            } else {
                emit(TokenKind::Whitespace, "\r", false);
                i += 1;
            }
            continue;
        }

        // Fast ASCII identifier path (covers >50% of Rust code tokens!)
        if b.is_ascii_alphabetic() || b == b'_' {
            if has_raw_strings
                && matches!(b, b'b' | b'c' | b'r')
                && let Some(end) = match_rust_raw_string(src, i)
            {
                emit(TokenKind::Code, &src[i..end], true);
                i = end;
                continue;
            }
            if b == b'r' && i + 1 < len && bytes[i + 1] == b'#' {
                let end = scan_rust_word_end(&src[i..], 2);
                if end > 2 {
                    emit(TokenKind::Code, &src[i..i + end], false);
                    i += end;
                    continue;
                }
            }
            let end = i + scan_rust_word_end(&src[i..], 1);
            emit(TokenKind::Code, &src[i..end], false);
            i = end;
            continue;
        }

        // Line comment // and block comment /* ... */ via 64-bit SWAR scans
        if b == b'/' && i + 1 < len {
            let next = bytes[i + 1];
            if next == b'/' {
                let start = i;
                i = crate::lex::scan::find_byte(bytes, b'\n', i + 2).unwrap_or(len);
                emit(TokenKind::Comment, &src[start..i], false);
                continue;
            }
            if next == b'*' {
                let start = i;
                i += 2;
                loop {
                    match crate::lex::scan::find_byte(bytes, b'*', i) {
                        Some(star) if star + 1 < len && bytes[star + 1] == b'/' => {
                            i = star + 2;
                            break;
                        }
                        Some(star) => i = star + 1,
                        None => {
                            i = len;
                            break;
                        }
                    }
                }
                emit(TokenKind::Comment, &src[start..i], false);
                continue;
            }
        }

        let rest = &src[i..];
        if b == b'\'' {
            if rest.starts_with("'r#") {
                let end = scan_rust_word_end(rest, 3);
                if end > 3 {
                    emit(TokenKind::Code, &rest[..end], false);
                    i += end;
                    continue;
                }
            }
            if let Some(end) = match_char_literal(rest) {
                emit(TokenKind::Code, &rest[..end], false);
                i += end;
                continue;
            }
            let end = scan_rust_word_end(rest, 1);
            if end > 1 {
                emit(TokenKind::Code, &rest[..end], false);
                i += end;
                continue;
            }
        }

        if b == b'#' {
            if let Some(end) = match_interpolation(rest) {
                emit(TokenKind::Code, &rest[..end], false);
                i += end;
                continue;
            }
            let start = i;
            i += 1;
            loop {
                match crate::lex::scan::find_byte(bytes, b'\n', i) {
                    Some(nl) if nl > start && bytes[nl - 1] == b'\\' => i = nl + 1,
                    Some(nl) => {
                        i = nl;
                        break;
                    }
                    None => {
                        i = len;
                        break;
                    }
                }
            }
            emit(TokenKind::Code, &src[start..i], false);
            continue;
        }

        if b == b'"' {
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            emit(TokenKind::Code, &src[start..i], false);
            continue;
        }

        if b.is_ascii_digit() {
            let end = scan_rust_number(src, bytes, i);
            emit(TokenKind::Code, &src[i..end], false);
            i = end;
            continue;
        }

        if let Some(op_len) = scan_rust_multi_op(bytes, i) {
            emit(TokenKind::Code, &src[i..i + op_len], false);
            i += op_len;
            continue;
        }

        if b < 0x80 {
            emit(TokenKind::Code, &src[i..i + 1], false);
            i += 1;
            continue;
        }

        let ch = rest.chars().next().expect("non-empty rest");
        if is_word_char(ch) {
            let end = i + scan_rust_word_end(rest, ch.len_utf8());
            emit(TokenKind::Code, &src[i..end], false);
            i = end;
        } else {
            let w = ch.len_utf8();
            emit(TokenKind::Code, &src[i..i + w], false);
            i += w;
        }
    }
}

pub fn tokenize_rust(source: &str) -> Vec<Token> {
    let mut tokens = Vec::with_capacity(source.len() / 4);
    scan_rust_source(source, |kind, text, is_raw_str| {
        if is_raw_str {
            let mut s = String::with_capacity(text.len() + 1);
            s.push('"');
            s.push_str(text);
            tokens.push(Token::new(s));
        } else if kind == TokenKind::Code {
            tokens.push(Token::new(text));
        } else {
            tokens.push(Token::with_kind(text, kind));
        }
    });
    tokens
}

fn scan_rust_number(src: &str, bytes: &[u8], start: usize) -> usize {
    let len = bytes.len();
    let mut i = start;
    if bytes[i] == b'0' && i + 2 < len {
        if matches!(bytes[i + 1], b'x' | b'X') && bytes[i + 2].is_ascii_hexdigit() {
            i += 2;
            while i < len && (bytes[i].is_ascii_hexdigit() || bytes[i] == b'_') {
                i += 1;
            }
            return i;
        }
        if matches!(bytes[i + 1], b'b' | b'B') && matches!(bytes[i + 2], b'0' | b'1') {
            i += 2;
            while i < len && matches!(bytes[i], b'0' | b'1' | b'_') {
                i += 1;
            }
            return i;
        }
    }
    while i < len && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
        i += 1;
    }
    if i + 1 < len && bytes[i] == b'.' && bytes[i + 1].is_ascii_digit() {
        i += 2;
        while i < len && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
            i += 1;
        }
        if i < len && matches!(bytes[i], b'e' | b'E') {
            let exp_start = i;
            i += 1;
            if i < len && matches!(bytes[i], b'+' | b'-') {
                i += 1;
            }
            let digits_start = i;
            while i < len && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
                i += 1;
            }
            if i == digits_start {
                i = exp_start;
            }
        }
        while let Some(next) = src[i..].chars().next() {
            if is_word_char(next) {
                i += next.len_utf8();
            } else {
                break;
            }
        }
        return i;
    }
    while let Some(next) = src[i..].chars().next() {
        if is_word_char(next) {
            i += next.len_utf8();
        } else {
            break;
        }
    }
    i
}

// =========================================================================
// RustStates (explicit state machine stack mirroring rust.py + golike.py)
// =========================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Global,
    TypeDef,
    TypeName,
    StructDef {
        depth: usize,
    },
    InterfaceDef {
        depth: usize,
    },
    FuncName,
    ExpectFuncDec,
    SkipTypeParams {
        depth: usize,
    },
    FuncDec {
        br_count: usize,
        param_nesting: usize,
    },
    ExpectFuncImpl {
        br_count: usize,
    },
    FuncImpl,
    MatchSubject {
        nesting: usize,
        blocks: usize,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FrameCallback {
    None,
    EndOfFunction,
    IfBodyClosed,
    EndMatch,
}

#[derive(Clone, Debug)]
struct Frame {
    state: State,
    callback: FrameCallback,
    in_match_arms: bool,
    seen_match_arm: bool,
    forgive_enclosing: bool,
    if_body_depths: Vec<usize>,
    else_pending: bool,
    paren_depth: usize,
    last_was_ident: bool,
    last_was_subject_block_kw: bool,
    brace_depth: usize,
}

impl Frame {
    fn new(in_match_arms: bool, callback: FrameCallback, context: &AnalysisContext) -> Self {
        let forgive_enclosing = context.forgive && context.current_function.name != "*global*";
        Self {
            state: State::Global,
            callback,
            in_match_arms,
            seen_match_arm: false,
            forgive_enclosing,
            if_body_depths: Vec::new(),
            else_pending: false,
            paren_depth: 0,
            last_was_ident: false,
            last_was_subject_block_kw: false,
            brace_depth: 0,
        }
    }
}

fn fold_signature(context: &mut AnalysisContext) {
    fold_into_enclosing_function(context);
    context.current_function.nloc -= 1;
    context.current_function.token_count -= 1;
}

struct RustMachine {
    stack: Vec<Frame>,
}

impl RustMachine {
    fn new(context: &AnalysisContext) -> Self {
        Self {
            stack: vec![Frame::new(false, FrameCallback::None, context)],
        }
    }

    #[inline]
    fn feed(&mut self, tok: &str, context: &mut AnalysisContext) {
        loop {
            let Some(frame) = self.stack.last() else {
                return;
            };
            let state = frame.state;
            let mut reprocess = false;

            match state {
                State::Global => {
                    // Check if a sub-state frame should close on `}`!
                    let is_subframe = self.stack.len() > 1;
                    if is_subframe {
                        let frame = self.stack.last_mut().unwrap();
                        if tok == "{" {
                            frame.brace_depth += 1;
                        } else if tok == "}" {
                            if frame.brace_depth == 0 {
                                self.pop_frame(context);
                                return;
                            }
                            frame.brace_depth -= 1;
                            if frame.brace_depth == 0 {
                                // Only match/if/func subframes entered AFTER `{` (so depth starts at 0)
                                // Wait: we track brace_depth starting at 0; an inner `{` makes it 1, its `}` makes it 0.
                                // The enclosing subframe's closing `}` hits `brace_depth == 0` above!
                            }
                        }
                    }

                    let f = self.stack.last_mut().unwrap();
                    if tok == "=>" {
                        if f.in_match_arms {
                            if f.seen_match_arm {
                                context.add_condition(1);
                            }
                            f.seen_match_arm = true;
                        }
                    } else if tok == "match" {
                        f.state = State::MatchSubject {
                            nesting: 0,
                            blocks: 0,
                        };
                    } else {
                        // _count_let_else
                        if tok != "else" {
                            f.else_pending = false;
                        }
                        if matches!(tok, "(" | "[") {
                            f.paren_depth += 1;
                        } else if matches!(tok, ")" | "]") && f.paren_depth > 0 {
                            f.paren_depth -= 1;
                        }
                        if tok == "else" {
                            if !f.else_pending {
                                context.add_condition(1);
                            }
                            f.else_pending = false;
                        } else if tok == "if" {
                            let pd = f.paren_depth;
                            f.if_body_depths.push(pd);
                            // fall through (if is not a GoLike keyword)
                        } else if tok == "{"
                            && f.if_body_depths.last().copied() == Some(f.paren_depth)
                        {
                            f.if_body_depths.pop();
                            // Note: we already incremented brace_depth above if subframe; undo it because subframe owns `{`..`}`!
                            if is_subframe && f.brace_depth > 0 {
                                f.brace_depth -= 1;
                            }
                            self.stack.push(Frame::new(
                                false,
                                FrameCallback::IfBodyClosed,
                                context,
                            ));
                        } else if tok == "fn" {
                            context.push_new_function("");
                            f.state = State::FuncName;
                        } else if tok == "type" {
                            f.state = State::TypeDef;
                        } else if tok == "{" {
                            // GoLikeStates: on `{` inside a subframe that wasn't `if` body,
                            // sub-state clones keep `}` balanced; already handled by brace_depth for subframes,
                            // and at top-level push a bare brace scope only if needed — wait:
                            // in GoLikeStates: `_state_global` on `{` does `sub_state(statemachine_clone)` so
                            // nested `{ ... }` doesn't leak `else_pending` or `in_match_arms`!
                            if is_subframe && f.brace_depth > 0 {
                                f.brace_depth -= 1;
                            }
                            self.stack
                                .push(Frame::new(false, FrameCallback::None, context));
                        }
                    }
                }
                State::TypeDef => {
                    if tok == "struct" {
                        self.stack.last_mut().unwrap().state = State::StructDef { depth: 0 };
                    } else if tok == "interface" {
                        self.stack.last_mut().unwrap().state = State::InterfaceDef { depth: 0 };
                    } else {
                        self.stack.last_mut().unwrap().state = State::TypeName;
                    }
                }
                State::TypeName => {
                    let f = self.stack.last_mut().unwrap();
                    if tok == "struct" {
                        f.state = State::StructDef { depth: 0 };
                    } else if tok == "interface" {
                        f.state = State::InterfaceDef { depth: 0 };
                    } else {
                        f.state = State::Global;
                        reprocess = true;
                    }
                }
                State::StructDef { mut depth } => {
                    if tok == "{" {
                        depth += 1;
                    } else if tok == "}" {
                        depth = depth.saturating_sub(1);
                    }
                    self.stack.last_mut().unwrap().state = if depth == 0 {
                        State::Global
                    } else {
                        State::StructDef { depth }
                    };
                }
                State::InterfaceDef { mut depth } => {
                    if tok == "{" {
                        depth += 1;
                    } else if tok == "}" {
                        depth = depth.saturating_sub(1);
                    }
                    self.stack.last_mut().unwrap().state = if depth == 0 {
                        State::Global
                    } else {
                        State::InterfaceDef { depth }
                    };
                }
                State::FuncName => {
                    if tok == "(" {
                        fold_signature(context);
                        self.stack.last_mut().unwrap().state = State::Global;
                        reprocess = true;
                    } else if tok != "`" {
                        context.add_to_function_name(tok);
                        self.stack.last_mut().unwrap().state = State::ExpectFuncDec;
                    }
                }
                State::ExpectFuncDec => {
                    if tok == "(" {
                        self.stack.last_mut().unwrap().state = State::FuncDec {
                            br_count: 0,
                            param_nesting: 0,
                        };
                        reprocess = true;
                    } else if tok == "<" {
                        self.stack.last_mut().unwrap().state = State::SkipTypeParams { depth: 1 };
                    } else if tok == "{" {
                        self.stack.last_mut().unwrap().state =
                            State::ExpectFuncImpl { br_count: 0 };
                        reprocess = true;
                    } else {
                        self.stack.last_mut().unwrap().state = State::Global;
                        reprocess = true;
                    }
                }
                State::SkipTypeParams { mut depth } => {
                    if tok == "<" {
                        depth += 1;
                    } else if tok == ">" {
                        depth -= 1;
                    }
                    self.stack.last_mut().unwrap().state = if depth == 0 {
                        State::ExpectFuncDec
                    } else {
                        State::SkipTypeParams { depth }
                    };
                }
                State::FuncDec {
                    mut br_count,
                    mut param_nesting,
                } => {
                    if tok == "(" {
                        br_count += 1;
                    } else if tok == ")" {
                        br_count = br_count.saturating_sub(1);
                    }
                    let last_is_ident = self.stack.last().unwrap().last_was_ident;
                    if tok == "(" && br_count == 1 {
                        param_nesting = 0;
                    } else {
                        if matches!(tok, "(" | "[" | "{" | "<") && (tok != "<" || last_is_ident) {
                            param_nesting += 1;
                        } else if matches!(tok, ")" | "]" | "}" | ">") && param_nesting > 0 {
                            param_nesting -= 1;
                        }
                        if !matches!(tok, "(" | ")") {
                            if tok == ","
                                && param_nesting > 0
                                && !context.current_function.full_parameters.is_empty()
                            {
                                if let Some(last) =
                                    context.current_function.full_parameters.last_mut()
                                {
                                    last.push_str(" ,");
                                }
                                context.add_to_long_name(" ,");
                            } else {
                                context.parameter(tok, None);
                            }
                        }
                    }
                    self.stack.last_mut().unwrap().state = if br_count == 0 {
                        State::ExpectFuncImpl { br_count: 0 }
                    } else {
                        State::FuncDec {
                            br_count,
                            param_nesting,
                        }
                    };
                }
                State::ExpectFuncImpl { mut br_count } => {
                    if tok == "{" {
                        let f = self.stack.last_mut().unwrap();
                        f.forgive_enclosing = false;
                        f.state = State::FuncImpl;
                        self.stack
                            .push(Frame::new(false, FrameCallback::EndOfFunction, context));
                    } else if matches!(tok, "[" | "(") {
                        br_count += 1;
                        self.stack.last_mut().unwrap().state = State::ExpectFuncImpl { br_count };
                    } else if matches!(tok, "]" | ")") && br_count > 0 {
                        br_count -= 1;
                        self.stack.last_mut().unwrap().state = State::ExpectFuncImpl { br_count };
                    } else if tok == ";" && br_count == 0 {
                        fold_signature(context);
                        if !self.stack.last().unwrap().forgive_enclosing {
                            context.forgive = false;
                        }
                        self.stack.last_mut().unwrap().state = State::Global;
                    }
                }
                State::FuncImpl => {
                    self.stack.last_mut().unwrap().state = State::Global;
                    reprocess = true;
                }
                State::MatchSubject {
                    mut nesting,
                    mut blocks,
                } => {
                    let last_was_subj = self.stack.last().unwrap().last_was_subject_block_kw;
                    if matches!(tok, "(" | "[") {
                        nesting += 1;
                        self.stack.last_mut().unwrap().state =
                            State::MatchSubject { nesting, blocks };
                    } else if matches!(tok, ")" | "]" | "}" | ";") && nesting == 0 {
                        self.stack.last_mut().unwrap().state = State::Global;
                        reprocess = true;
                    } else if matches!(tok, ")" | "]" | "}") {
                        nesting = nesting.saturating_sub(1);
                        self.stack.last_mut().unwrap().state =
                            State::MatchSubject { nesting, blocks };
                    } else if tok == "{" {
                        if nesting > 0 || last_was_subj {
                            nesting += 1;
                            self.stack.last_mut().unwrap().state =
                                State::MatchSubject { nesting, blocks };
                        } else if blocks > 0 {
                            blocks -= 1;
                            nesting += 1;
                            self.stack.last_mut().unwrap().state =
                                State::MatchSubject { nesting, blocks };
                        } else {
                            self.stack
                                .push(Frame::new(true, FrameCallback::EndMatch, context));
                        }
                    } else if SUBJECT_KEYWORDS_BEFORE_BLOCK.contains(&tok) && nesting == 0 {
                        blocks += 1;
                        self.stack.last_mut().unwrap().state =
                            State::MatchSubject { nesting, blocks };
                    }
                }
            }

            if let Some(f) = self.stack.last_mut() {
                f.last_was_ident = is_identifier(tok);
                f.last_was_subject_block_kw = SUBJECT_BLOCK_KEYWORDS.contains(&tok);
            }

            if !reprocess {
                break;
            }
        }
    }

    fn pop_frame(&mut self, context: &mut AnalysisContext) {
        let Some(popped) = self.stack.pop() else {
            return;
        };
        match popped.callback {
            FrameCallback::None => {}
            FrameCallback::EndOfFunction => {
                context.end_of_function();
                if let Some(parent) = self.stack.last_mut() {
                    parent.state = State::Global;
                }
            }
            FrameCallback::IfBodyClosed => {
                if let Some(parent) = self.stack.last_mut() {
                    parent.else_pending = true;
                }
            }
            FrameCallback::EndMatch => {
                if let Some(parent) = self.stack.last_mut() {
                    parent.state = State::Global;
                }
            }
        }
    }
}

/// Zero-allocation direct streaming Rust analyzer (default path when no extensions are loaded).
pub fn analyze_direct(
    _filename: &str,
    source: &str,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut machine = RustMachine::new(context);
    let mut last_was_closure_opener = false;
    let mut last_was_dot = false;
    let mut interp_buf = String::new();

    scan_rust_source(source, |kind, text, is_raw_str| {
        if context.generated_code {
            return;
        }
        match kind {
            TokenKind::Newline => {
                context.process_newline_direct();
                return;
            }
            TokenKind::Whitespace => return,
            TokenKind::Comment => {
                context.process_comment_direct(text);
                return;
            }
            _ => {}
        }

        if is_raw_str {
            if context.process_code_direct_flagged(text, true, true) {
                machine.feed("\"r", context);
            }
            last_was_closure_opener = false;
            last_was_dot = false;
            return;
        }

        if text == "||" && last_was_closure_opener {
            if context.process_code_direct_flagged("|", false, false) {
                machine.feed("|", context);
            }
            last_was_closure_opener = true;
            last_was_dot = false;
            return;
        }

        if text.starts_with('#') && is_full_interpolation(text) {
            if text.ends_with('(') {
                if context.process_code_direct_flagged("#", false, false) {
                    machine.feed("#", context);
                }
                if context.process_code_direct_flagged("(", false, false) {
                    machine.feed("(", context);
                }
                last_was_closure_opener = true;
                last_was_dot = false;
                return;
            }
            if text
                .as_bytes()
                .get(1)
                .is_some_and(|b| (*b as char).is_whitespace())
            {
                interp_buf.clear();
                interp_buf.push('#');
                interp_buf.push_str(text[1..].trim_start());
                if context.process_code_direct_flagged(&interp_buf, false, false) {
                    machine.feed(&interp_buf, context);
                }
                last_was_closure_opener = false;
                last_was_dot = false;
                return;
            }
        }

        if last_was_dot
            && text.as_bytes().first().is_some_and(u8::is_ascii_digit)
            && let Some((first_idx, nested_idx)) = text.split_once('.')
        {
            for part in [first_idx, ".", nested_idx] {
                if context.process_code_direct_flagged(part, false, false) {
                    machine.feed(part, context);
                }
            }
            last_was_closure_opener = false;
            last_was_dot = false;
            return;
        }

        if context.process_code_direct_flagged(text, true, false) {
            machine.feed(text, context);
        }
        last_was_closure_opener = CLOSURE_OPENERS.contains(&text);
        last_was_dot = text == ".";
    });
    Ok(())
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut machine = RustMachine::new(context);
    let mut last: Option<String> = None;

    for token in tokens {
        if token.is_newline() {
            let _ = context.process_token_ref(&token);
            continue;
        }
        if token.is_whitespace() {
            continue;
        }
        if token.is_comment() {
            // Comments do not update `last` (rust.py: comments do not end an expression)
            let _ = context.process_token_ref(&token);
            continue;
        }

        // Empty closure opener `||` -> `|` (so it is NOT counted as logical OR!)
        if token.text == "||"
            && last
                .as_deref()
                .is_some_and(|prev| CLOSURE_OPENERS.contains(&prev))
        {
            let pipe = Token::new("|");
            if let Some(processed) = context.process_token_ref(&pipe) {
                machine.feed(processed.text.as_str(), context);
            }
            last = Some("|".to_owned());
            continue;
        }

        // Macro interpolations (#ident / #(...) / # ident)
        if token.kind == TokenKind::Code
            && token.text.starts_with('#')
            && is_full_interpolation(&token.text)
        {
            if token.text.ends_with('(') {
                let hash = Token::new("#");
                if let Some(processed) = context.process_token_ref(&hash) {
                    machine.feed(processed.text.as_str(), context);
                }
                let lparen = Token::new("(");
                if let Some(processed) = context.process_token_ref(&lparen) {
                    machine.feed(processed.text.as_str(), context);
                }
                last = Some("(".to_owned());
                continue;
            }
            if token
                .text
                .as_bytes()
                .get(1)
                .is_some_and(|b| (*b as char).is_whitespace())
            {
                let normalized = format!("#{}", token.text[1..].trim_start());
                let norm_tok = Token::new(&normalized);
                if let Some(processed) = context.process_token_ref(&norm_tok) {
                    machine.feed(processed.text.as_str(), context);
                }
                last = Some(normalized);
                continue;
            }
        }

        if last.as_deref() == Some(".")
            && token
                .text
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_digit)
            && let Some((first_idx, nested_idx)) = token.text.split_once('.')
        {
            for part in [first_idx, ".", nested_idx] {
                let part_tok = Token::new(part);
                if let Some(processed) = context.process_token_ref(&part_tok) {
                    machine.feed(processed.text.as_str(), context);
                }
            }
            last = Some(nested_idx.to_owned());
            continue;
        }

        let last_text = token.text.clone();
        if let Some(processed) = context.process_token_ref(&token) {
            machine.feed(processed.text.as_str(), context);
        }
        last = Some(last_text);
    }

    Ok(())
}
