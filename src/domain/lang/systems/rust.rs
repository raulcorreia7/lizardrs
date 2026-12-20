use crate::domain::lang::let_item::fold_into_enclosing_function;
use crate::domain::context::AnalysisContext;
use crate::domain::lang::ReaderSpec;
use crate::lex::{Token, TokenKind};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["rs"],
    language_names: &["rust"],
    conditions: &["if", "for", "while", "loop", "catch", "where", "&&", "||", "?"],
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
        if bytes.len() >= 5 && bytes[2] == b'x' {
            if bytes[3].is_ascii_hexdigit() && bytes[4].is_ascii_hexdigit() && bytes.get(5) == Some(&b'\'')
            {
                return Some(6);
            }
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
        if let Some(esc) = rest[2..].chars().next() {
            if esc != '\n' {
                let after = 2 + esc.len_utf8();
                if rest.as_bytes().get(after) == Some(&b'\'') {
                    return Some(after + 1);
                }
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
            if prev_ok {
                if let Some((body_start, hashes)) = match_raw_string_opener(source, i) {
                    let close = format!("\"{}", "#".repeat(hashes));
                    let end = source[body_start..]
                        .find(&close)
                        .map_or(len, |rel| body_start + rel + close.len());
                    out.push_str(&source[i..end]);
                    i = end;
                    continue;
                }
            }
        }
        if bytes[i] == b'\'' {
            if let Some(clen) = match_char_literal(&source[i..]) {
                out.push_str(&source[i..i + clen]);
                i += clen;
                continue;
            }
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
    if pos > 0 {
        if let Some(prev) = source[..pos].chars().next_back() {
            if prev.is_ascii_alphanumeric()
                || matches!(prev, '_' | '\'' | '"' | '#')
                || is_non_ascii_ident_char(prev)
            {
                return None;
            }
        }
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
    if let Some(ch) = source[end..].chars().next() {
        if is_rust_ident_start(ch) {
            end += ch.len_utf8();
            while let Some(next) = source[end..].chars().next() {
                if is_rust_ident_continue(next) {
                    end += next.len_utf8();
                } else {
                    break;
                }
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

pub fn tokenize_rust(source: &str) -> Vec<Token> {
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
    let mut tokens = Vec::new();
    let mut i = 0;

    while i < len {
        let rest = &src[i..];
        let b = bytes[i];

        if b == b'\n' {
            tokens.push(Token::with_kind("\n", TokenKind::Newline));
            i += 1;
            continue;
        }
        if b == b'\r' {
            if i + 1 < len && bytes[i + 1] == b'\n' {
                tokens.push(Token::with_kind("\n", TokenKind::Newline));
                i += 2;
            } else {
                tokens.push(Token::with_kind("\r", TokenKind::Whitespace));
                i += 1;
            }
            continue;
        }
        if b == b' ' || b == b'\t' || b == 0x0b || b == 0x0c {
            let start = i;
            i += 1;
            while i < len && matches!(bytes[i], b' ' | b'\t' | 0x0b | 0x0c) {
                i += 1;
            }
            tokens.push(Token::with_kind(&src[start..i], TokenKind::Whitespace));
            continue;
        }

        // Line comment //
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            let start = i;
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            tokens.push(Token::with_kind(&src[start..i], TokenKind::Comment));
            continue;
        }

        // Block comment /* ... */ (already flattened!)
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = if i + 1 < len { i + 2 } else { len };
            tokens.push(Token::with_kind(&src[start..i], TokenKind::Comment));
            continue;
        }

        // Raw lifetime 'r#\w+
        if b == b'\'' && rest.starts_with("'r#") {
            let mut j = 3;
            while let Some(ch) = rest[j..].chars().next() {
                if is_word_char(ch) {
                    j += ch.len_utf8();
                } else {
                    break;
                }
            }
            if j > 3 {
                tokens.push(Token::new(&rest[..j]));
                i += j;
                continue;
            }
        }

        // Macro interpolation #ident / #r#ident / #( (before `#` can start a C-style macro)
        if b == b'#' {
            if let Some(end) = match_interpolation(rest) {
                tokens.push(Token::new(&rest[..end]));
                i += end;
                continue;
            }
            // Otherwise C-like preprocessor macro `#...` to EOL (matching CodeReader)
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len && bytes[i + 1] == b'\n' {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'\n' {
                    break;
                }
                i += 1;
            }
            tokens.push(Token::new(&src[start..i]));
            continue;
        }

        // Raw strings [bc]?r#*"..."#* (checked BEFORE raw identifier `r#ident` and regular identifiers!)
        if has_raw_strings && matches!(b, b'b' | b'c' | b'r') {
            if let Some(end) = match_rust_raw_string(src, i) {
                // Prefix with '"' so extensions identify string tokens by leading quote (rust.py:_rust_token_text)
                tokens.push(Token::new(format!("\"{}", &src[i..end])));
                i = end;
                continue;
            }
        }

        // Raw identifier r#\w+
        if b == b'r' && rest.starts_with("r#") {
            let mut j = 2;
            while let Some(ch) = rest[j..].chars().next() {
                if is_word_char(ch) {
                    j += ch.len_utf8();
                } else {
                    break;
                }
            }
            if j > 2 {
                tokens.push(Token::new(&rest[..j]));
                i += j;
                continue;
            }
        }

        // Char literal (before lifetime!)
        if b == b'\'' {
            if let Some(end) = match_char_literal(rest) {
                tokens.push(Token::new(&rest[..end]));
                i += end;
                continue;
            }
            // Lifetime / label '\w+\b
            let mut j = 1;
            while let Some(ch) = rest[j..].chars().next() {
                if is_word_char(ch) {
                    j += ch.len_utf8();
                } else {
                    break;
                }
            }
            if j > 1 {
                tokens.push(Token::new(&rest[..j]));
                i += j;
                continue;
            }
        }

        // Regular double-quoted string "..."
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
            tokens.push(Token::new(&src[start..i]));
            continue;
        }

        if b.is_ascii_digit() {
            let end = scan_rust_number(src, bytes, i);
            tokens.push(Token::new(&src[i..end]));
            i = end;
            continue;
        }
        if let Some(ch) = rest.chars().next() {
            if is_word_char(ch) {
                let start = i;
                i += ch.len_utf8();
                while let Some(next) = src[i..].chars().next() {
                    if is_word_char(next) {
                        i += next.len_utf8();
                    } else {
                        break;
                    }
                }
                tokens.push(Token::new(&src[start..i]));
                continue;
            }
        }

        // Multi-char operators matching token_pattern.py + rust.py PR #858
        let multi = [
            "===", "!==", ">>>", "...", "..=", "..", "&&", "||", "==", "!=", "<=", ">=", "=>",
            "->", "::", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "++", "--", ".*", "->*",
        ]
        .iter()
        .find(|op| rest.starts_with(**op))
        .copied();
        if let Some(op) = multi {
            tokens.push(Token::new(op));
            i += op.len();
            continue;
        }

        let ch = rest.chars().next().expect("non-empty rest");
        tokens.push(Token::new(&rest[..ch.len_utf8()]));
        i += ch.len_utf8();
    }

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

#[derive(Clone, Debug, PartialEq, Eq)]
enum State {
    Global,
    TypeDef,
    TypeName,
    StructDef { depth: usize },
    InterfaceDef { depth: usize },
    FuncName,
    ExpectFuncDec,
    SkipTypeParams { depth: usize },
    FuncDec { br_count: usize, param_nesting: usize },
    ExpectFuncImpl { br_count: usize },
    FuncImpl,
    MatchSubject { nesting: usize, blocks: usize },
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
    last_token: Option<String>,
    brace_depth: usize,
}

impl Frame {
    fn new(in_match_arms: bool, callback: FrameCallback, context: &AnalysisContext) -> Self {
        let forgive_enclosing =
            context.forgive && context.current_function.name != "*global*";
        Self {
            state: State::Global,
            callback,
            in_match_arms,
            seen_match_arm: false,
            forgive_enclosing,
            if_body_depths: Vec::new(),
            else_pending: false,
            paren_depth: 0,
            last_token: None,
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

    fn feed(&mut self, token: &str, context: &mut AnalysisContext) {
        let mut current = token.to_owned();
        loop {
            let tok = current.as_str();
            let Some(frame) = self.stack.last() else {
                return;
            };
            let state = frame.state.clone();
            let mut next_tok: Option<String> = None;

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
                        next_tok = Some(tok.to_owned());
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
                        next_tok = Some(tok.to_owned());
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
                        next_tok = Some(tok.to_owned());
                    } else if tok == "<" {
                        self.stack.last_mut().unwrap().state = State::SkipTypeParams { depth: 1 };
                    } else if tok == "{" {
                        self.stack.last_mut().unwrap().state = State::ExpectFuncImpl { br_count: 0 };
                        next_tok = Some(tok.to_owned());
                    } else {
                        self.stack.last_mut().unwrap().state = State::Global;
                        next_tok = Some(tok.to_owned());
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
                    let last_is_ident = self
                        .stack
                        .last()
                        .unwrap()
                        .last_token
                        .as_deref()
                        .is_some_and(is_identifier);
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
                        self.stack.push(Frame::new(
                            false,
                            FrameCallback::EndOfFunction,
                            context,
                        ));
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
                    // Handled by subframe with EndOfFunction callback
                    self.stack.last_mut().unwrap().state = State::Global;
                    next_tok = Some(tok.to_owned());
                }
                State::MatchSubject {
                    mut nesting,
                    mut blocks,
                } => {
                    let last = self.stack.last().unwrap().last_token.clone();
                    if matches!(tok, "(" | "[") {
                        nesting += 1;
                        self.stack.last_mut().unwrap().state =
                            State::MatchSubject { nesting, blocks };
                    } else if matches!(tok, ")" | "]" | "}" | ";") && nesting == 0 {
                        self.stack.last_mut().unwrap().state = State::Global;
                        next_tok = Some(tok.to_owned());
                    } else if matches!(tok, ")" | "]" | "}") {
                        nesting = nesting.saturating_sub(1);
                        self.stack.last_mut().unwrap().state =
                            State::MatchSubject { nesting, blocks };
                    } else if tok == "{" {
                        if nesting > 0
                            || last
                                .as_deref()
                                .is_some_and(|l| SUBJECT_BLOCK_KEYWORDS.contains(&l))
                        {
                            nesting += 1;
                            self.stack.last_mut().unwrap().state =
                                State::MatchSubject { nesting, blocks };
                        } else if blocks > 0 {
                            blocks -= 1;
                            nesting += 1;
                            self.stack.last_mut().unwrap().state =
                                State::MatchSubject { nesting, blocks };
                        } else {
                            self.stack.push(Frame::new(
                                true,
                                FrameCallback::EndMatch,
                                context,
                            ));
                        }
                    } else if SUBJECT_KEYWORDS_BEFORE_BLOCK.contains(&tok) && nesting == 0 {
                        blocks += 1;
                        self.stack.last_mut().unwrap().state =
                            State::MatchSubject { nesting, blocks };
                    }
                }
            }

            if let Some(f) = self.stack.last_mut() {
                f.last_token = Some(tok.to_owned());
            }

            if let Some(t) = next_tok {
                current = t;
            } else {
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
        if token.kind == TokenKind::Code && token.text.starts_with('#') && is_full_interpolation(&token.text) {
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
            if token.text.as_bytes().get(1).is_some_and(|b| (*b as char).is_whitespace()) {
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
            && token.text.as_bytes().first().is_some_and(u8::is_ascii_digit)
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
