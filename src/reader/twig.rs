use std::collections::BTreeMap;

use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{Token, TokenKind};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["twig"],
    language_names: &["twig"],
    conditions: &["if", "elseif", "for", "and", "or", "?"],
    tokenize: tokenize_twig,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

const KEYWORDS: &[&str] = &["and", "else", "elseif", "for", "if", "or"];
const TAG_KEYWORDS: &[&str] = &["else", "elseif", "for", "if"];
const STRUCTURES: &[&str] = &["for", "if"];
const FOREIGN: &[&str] = &[
    "catch", "do", "elif", "except", "finally", "foreach", "switch", "try", "while", "with",
];
const FOREIGN_NAMES: &[&str] = &[
    "catch", "do", "elif", "except", "finally", "foreach", "goto", "return", "switch", "try",
    "while", "with",
];
const CODE_TAGS: &[&str] = &[
    "apply",
    "autoescape",
    "cache",
    "deprecated",
    "do",
    "embed",
    "filter",
    "flush",
    "for",
    "guard",
    "if",
    "include",
    "raw",
    "sandbox",
    "set",
    "spaceless",
    "types",
    "verbatim",
    "with",
];

fn is_keyword(s: &str) -> bool {
    KEYWORDS.binary_search(&s).is_ok()
}

fn is_tag_keyword(s: &str) -> bool {
    TAG_KEYWORDS.binary_search(&s).is_ok()
}

fn is_structure(s: &str) -> bool {
    STRUCTURES.binary_search(&s).is_ok()
}

fn is_foreign(s: &str) -> bool {
    FOREIGN.binary_search(&s).is_ok()
}

fn is_foreign_name(s: &str) -> bool {
    FOREIGN_NAMES.binary_search(&s).is_ok()
}

fn is_code_tag(s: &str) -> bool {
    CODE_TAGS.binary_search(&s).is_ok()
}

fn is_name_start(ch: char) -> bool {
    let code = ch as u32;
    if code > 0x7e {
        return true;
    }
    ch.is_ascii_alphabetic() || ch == '_'
}

fn is_name_continue(ch: char) -> bool {
    let code = ch as u32;
    if code > 0x7e {
        return true;
    }
    ch.is_ascii_alphanumeric() || ch == '_'
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

#[derive(Clone, Debug)]
struct RawTwigTok {
    text: String,
    kind: TokenKind,
    is_tag_name: bool,
    quoted_name: Option<String>,
}

impl RawTwigTok {
    fn code(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            kind: TokenKind::Code,
            is_tag_name: false,
            quoted_name: None,
        }
    }

    fn newline() -> Self {
        Self {
            text: "\n".to_owned(),
            kind: TokenKind::Newline,
            is_tag_name: false,
            quoted_name: None,
        }
    }

    fn comment(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            kind: TokenKind::Comment,
            is_tag_name: false,
            quoted_name: None,
        }
    }

    fn name(word: &str) -> Self {
        Self {
            text: format!("'{word}'"),
            kind: TokenKind::Code,
            is_tag_name: false,
            quoted_name: Some(word.to_owned()),
        }
    }

    fn tag_name(word: &str, force_quote: bool) -> Self {
        let quoted = force_quote || is_foreign(word);
        Self {
            text: if quoted {
                format!("'{word}'")
            } else {
                word.to_owned()
            },
            kind: TokenKind::Code,
            is_tag_name: true,
            quoted_name: quoted.then(|| word.to_owned()),
        }
    }

    fn logical_name(&self) -> &str {
        self.quoted_name.as_deref().unwrap_or(&self.text)
    }

    fn into_token(self) -> Token {
        let mut tok = Token::with_kind(self.text, self.kind);
        // Encode `_TagName` vs `_Name` metadata without extending `Token`:
        // - `interpolation_delimiter == true` => `_TagName`
        // - `member_name == true` => quoted `_Name` or quoted `_TagName`
        tok.interpolation_delimiter = self.is_tag_name;
        tok.member_name = self.quoted_name.is_some();
        tok
    }
}

fn push_text_tokens(text: &str, out: &mut Vec<Token>) {
    // Matches _TEXT = r'\S[^\n]*(?:\n[^\S\n]*\S[^\n]*)*|\n'
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    while i < len {
        let b = bytes[i];
        if b == b'\n' {
            out.push(Token::with_kind("\n", TokenKind::Newline));
            i += 1;
            continue;
        }
        if b.is_ascii_whitespace()
            || text[i..]
                .chars()
                .next()
                .is_some_and(|c| c.is_whitespace() && c != '\n')
        {
            let ch = text[i..].chars().next().unwrap();
            i += ch.len_utf8();
            continue;
        }
        // Start of a non-whitespace run spanning consecutive non-blank lines
        let start = i;
        loop {
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            // Peek past `\n` and horizontal whitespace to see if next line is non-blank
            if i < len && bytes[i] == b'\n' {
                let mut j = i + 1;
                while j < len {
                    let ch = text[j..].chars().next().unwrap();
                    if ch != '\n' && ch.is_whitespace() {
                        j += ch.len_utf8();
                    } else {
                        break;
                    }
                }
                if j < len && bytes[j] != b'\n' {
                    i = j;
                    continue;
                }
            }
            break;
        }
        out.push(Token::new(format!("\"{}\"", &text[start..i])));
    }
}

fn find_opening(source: &str, from: usize) -> Option<(usize, usize, u8)> {
    // Matches \{([{%#])[-~]?
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut i = from;
    while i + 1 < len {
        if bytes[i] == b'{' && matches!(bytes[i + 1], b'{' | b'%' | b'#') {
            let kind = bytes[i + 1];
            let mut end = i + 2;
            if end < len && matches!(bytes[end], b'-' | b'~') {
                end += 1;
            }
            return Some((i, end, kind));
        }
        i += 1;
    }
    None
}

fn match_closing(source: &str, pos: usize, kind: u8) -> Option<usize> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut i = pos;
    if i < len && matches!(bytes[i], b'-' | b'~') {
        i += 1;
    }
    if kind == b'{' {
        if i + 1 < len && bytes[i] == b'}' && bytes[i + 1] == b'}' {
            return Some(i + 2);
        }
    } else if i + 1 < len && bytes[i] == b'%' && bytes[i + 1] == b'}' {
        return Some(i + 2);
    }
    None
}

fn match_verbatim_open(source: &str, pos: usize) -> Option<(&'static str, usize, usize, usize)> {
    // \s*(verbatim|raw)\s*[-~]?%\}
    // Returns (word, word_start, word_end, match_end)
    let len = source.len();
    let mut i = pos;
    while i < len {
        let ch = source[i..].chars().next().unwrap();
        if ch.is_whitespace() {
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    let word = if source[i..].starts_with("verbatim") {
        "verbatim"
    } else if source[i..].starts_with("raw") {
        "raw"
    } else {
        return None;
    };
    let word_start = i;
    let word_end = i + word.len();
    let mut j = word_end;
    while j < len {
        let ch = source[j..].chars().next().unwrap();
        if ch.is_whitespace() {
            j += ch.len_utf8();
        } else {
            break;
        }
    }
    let end = match_closing(source, j, b'%')?;
    Some((word, word_start, word_end, end))
}

fn find_verbatim_end(source: &str, from: usize, word: &str) -> Option<(usize, usize)> {
    // \{%[-~]?\s*end<word>\s*[-~]?%\}
    let end_word = if word == "verbatim" {
        "endverbatim"
    } else {
        "endraw"
    };
    let len = source.len();
    let mut search = from;
    while let Some((start, after_open, kind)) = find_opening(source, search) {
        if kind == b'%' {
            let mut j = after_open;
            while j < len {
                let ch = source[j..].chars().next().unwrap();
                if ch.is_whitespace() {
                    j += ch.len_utf8();
                } else {
                    break;
                }
            }
            if source[j..].starts_with(end_word) {
                let mut k = j + end_word.len();
                while k < len {
                    let ch = source[k..].chars().next().unwrap();
                    if ch.is_whitespace() {
                        k += ch.len_utf8();
                    } else {
                        break;
                    }
                }
                if let Some(end) = match_closing(source, k, b'%') {
                    return Some((start, end));
                }
            }
        }
        search = after_open;
    }
    None
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NestItem {
    Paren,
    Bracket,
    Brace,
    Quote,
    Interp,
}

struct ExpressionLexer<'a> {
    source: &'a str,
    kind: u8,
    tokens: Vec<RawTwigTok>,
    nesting: Vec<NestItem>,
    braces: usize,
    previous: Option<String>,
}

impl<'a> ExpressionLexer<'a> {
    fn new(source: &'a str, kind: u8) -> Self {
        Self {
            source,
            kind,
            tokens: Vec::new(),
            nesting: Vec::new(),
            braces: 0,
            previous: None,
        }
    }

    fn may_close(&self) -> bool {
        self.braces == 0 || self.kind == b'%'
    }

    fn read(&mut self, mut pos: usize) -> Option<usize> {
        let bytes = self.source.as_bytes();
        let end = bytes.len();
        while pos < end {
            if self.nesting.last() == Some(&NestItem::Quote) {
                pos = self.string_part(pos);
                continue;
            }
            // Horizontal whitespace [^\S\n]+
            if let Some(ch) = self.source[pos..].chars().next() {
                if ch != '\n' && ch.is_whitespace() {
                    pos += ch.len_utf8();
                    while pos < end {
                        let c = self.source[pos..].chars().next().unwrap();
                        if c != '\n' && c.is_whitespace() {
                            pos += c.len_utf8();
                        } else {
                            break;
                        }
                    }
                    continue;
                }
            }
            if self.may_close() {
                if let Some(close_end) = match_closing(self.source, pos, self.kind) {
                    return Some(close_end);
                }
            }
            if bytes[pos] == b'#' {
                // Inline comment to end of line
                pos = self.source[pos..]
                    .find('\n')
                    .map_or(end, |rel| pos + rel);
                continue;
            }
            let (tok_text, next_pos) = self.next_expr_token(pos);
            pos = next_pos;
            self.push_token(tok_text);
        }
        None
    }

    fn string_part(&mut self, pos: usize) -> usize {
        // (?:\\.|[^"\\#]|#(?!\{))*
        let bytes = self.source.as_bytes();
        let len = bytes.len();
        let mut i = pos;
        while i < len {
            let b = bytes[i];
            if b == b'\\' && i + 1 < len {
                let ch = self.source[i + 1..].chars().next().unwrap();
                i += 1 + ch.len_utf8();
                continue;
            }
            if b == b'"' {
                break;
            }
            if b == b'#' && i + 1 < len && bytes[i + 1] == b'{' {
                break;
            }
            let ch = self.source[i..].chars().next().unwrap();
            i += ch.len_utf8();
        }
        let quoted = format!("\"{}\"", &self.source[pos..i]);
        self.previous = Some(quoted.clone());
        self.tokens.push(RawTwigTok::code(quoted));
        if i + 1 < len && bytes[i] == b'#' && bytes[i + 1] == b'{' {
            self.nesting.push(NestItem::Interp);
            self.braces += 1;
            return i + 2;
        }
        self.nesting.pop();
        if i < len && bytes[i] == b'"' {
            i + 1
        } else {
            i
        }
    }

    fn next_expr_token(&self, pos: usize) -> (String, usize) {
        let rest = &self.source[pos..];
        let bytes = rest.as_bytes();
        let len = bytes.len();

        // b-(?:and|or|xor)(?!\w)
        for op in ["b-and", "b-xor", "b-or"] {
            if let Some(after) = rest.strip_prefix(op) {
                if !after.chars().next().is_some_and(is_word_char) {
                    return (op.to_owned(), pos + op.len());
                }
            }
        }

        // Name
        if let Some(first) = rest.chars().next() {
            if is_name_start(first) {
                let mut i = first.len_utf8();
                while i < len {
                    let ch = rest[i..].chars().next().unwrap();
                    if is_name_continue(ch) {
                        i += ch.len_utf8();
                    } else {
                        break;
                    }
                }
                return (rest[..i].to_owned(), pos + i);
            }
        }

        // Number \d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d+)?
        if bytes[0].is_ascii_digit() {
            let mut i = 1;
            while i < len && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
                i += 1;
            }
            if i + 1 < len && bytes[i] == b'.' && bytes[i + 1].is_ascii_digit() {
                i += 2;
                while i < len && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
                    i += 1;
                }
            }
            if i < len && matches!(bytes[i], b'e' | b'E') {
                let e_pos = i;
                i += 1;
                if i < len && matches!(bytes[i], b'+' | b'-') {
                    i += 1;
                }
                if i < len && bytes[i].is_ascii_digit() {
                    while i < len && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                } else {
                    i = e_pos;
                }
            }
            return (rest[..i].to_owned(), pos + i);
        }

        // Single-quoted string '(?:\\.|[^'\\])*'
        if bytes[0] == b'\'' {
            let mut i = 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    let ch = rest[i + 1..].chars().next().unwrap();
                    i += 1 + ch.len_utf8();
                    continue;
                }
                if bytes[i] == b'\'' {
                    return (rest[..i + 1].to_owned(), pos + i + 1);
                }
                let ch = rest[i..].chars().next().unwrap();
                i += ch.len_utf8();
            }
            // Unclosed single quote falls back to single char '.'
            return ("'".to_owned(), pos + 1);
        }

        // ?[ \t]*:
        if bytes[0] == b'?' {
            let mut i = 1;
            while i < len && matches!(bytes[i], b' ' | b'\t') {
                i += 1;
            }
            if i < len && bytes[i] == b':' {
                return (rest[..i + 1].to_owned(), pos + i + 1);
            }
        }

        // Multi-char operators
        for op in [
            "...", "===", "!==", "<=>", "..", "?.", "??", "==", "!=", "<=", ">=", "=>", "**", "//",
        ] {
            if rest.starts_with(op) {
                return (op.to_owned(), pos + op.len());
            }
        }

        let ch = rest.chars().next().unwrap();
        (rest[..ch.len_utf8()].to_owned(), pos + ch.len_utf8())
    }

    fn join_ternary(&mut self) {
        if let Some(idx) = self.tokens.iter().rposition(|t| t.text == "?") {
            self.tokens[idx].text = "?:".to_owned();
            self.previous = Some("?:".to_owned());
        }
    }

    fn push_token(&mut self, mut tok: String) {
        if tok == "\n" {
            self.tokens.push(RawTwigTok::newline());
            return;
        }
        if tok == "\"" {
            self.nesting.push(NestItem::Quote);
            return;
        }
        if tok.starts_with('?') && tok.ends_with(':') {
            tok = "?:".to_owned();
        } else if tok == "_self" {
            tok = "self".to_owned();
        } else if tok == ":" && self.previous.as_deref() == Some("?") {
            self.join_ternary();
            return;
        }

        let mut item = RawTwigTok::code(tok.clone());
        if tok == "(" {
            self.nesting.push(NestItem::Paren);
        } else if tok == "[" {
            self.nesting.push(NestItem::Bracket);
        } else if tok == "{" {
            self.nesting.push(NestItem::Brace);
            self.braces += 1;
        } else if matches!(tok.as_str(), ")" | "]" | "}") && !self.nesting.is_empty() {
            let opener = self.nesting.pop().unwrap();
            if matches!(opener, NestItem::Brace | NestItem::Interp) {
                self.braces = self.braces.saturating_sub(1);
            }
            if opener == NestItem::Interp {
                return;
            }
        } else if is_keyword(&tok) {
            if matches!(self.previous.as_deref(), Some("." | "?.")) {
                item = RawTwigTok::name(&tok);
            }
        } else if matches!(tok.as_str(), ":" | "=")
            && self.previous.as_deref().is_some_and(is_keyword)
        {
            if let Some(prev_word) = self.previous.clone() {
                if let Some(last_tok) = self.tokens.last_mut() {
                    *last_tok = RawTwigTok::name(&prev_word);
                }
            }
        }

        if item.text == "{" {
            item.text = "[".to_owned();
        } else if item.text == "}" {
            item.text = "]".to_owned();
        }
        self.previous = Some(item.text.clone());
        self.tokens.push(item);
    }
}

fn mark_names(tokens: &mut [RawTwigTok], start: usize, tag: Option<&str>) {
    let mut in_seen = false;
    for pos in start..tokens.len() {
        if tokens[pos].kind == TokenKind::Newline {
            continue;
        }
        let text = tokens[pos].text.clone();
        if is_tag_keyword(&text) && !(in_seen && text == "if") {
            tokens[pos] = RawTwigTok::name(&text);
        } else if is_foreign_name(&text) {
            tokens[pos] = RawTwigTok::name(&text);
        } else if text == "in" && tag == Some("for") {
            in_seen = true;
        } else if is_keyword(&text)
            && pos == start
            && matches!(tag, Some("block" | "endblock" | "macro"))
        {
            tokens[pos] = RawTwigTok::name(&text);
        }
    }
}

fn tag_tokens(
    tokens: &mut [RawTwigTok],
    structures: &mut Vec<&'static str>,
) -> (&'static str, &'static str) {
    let first_word_idx = tokens.iter().position(|t| t.kind != TokenKind::Newline);
    let name = first_word_idx
        .map(|i| tokens[i].text.clone())
        .unwrap_or_default();
    let mut opening = "{%";
    let mut closing = ";";
    let top = structures.last().copied();
    if is_structure(&name) {
        let s = if name == "if" { "if" } else { "for" };
        structures.push(s);
        closing = "{";
    } else if name == "guard" {
        structures.push("guard");
    } else if name == "endguard" && top == Some("guard") {
        structures.pop();
    } else if (name == "elseif" && top == Some("if"))
        || (name == "else" && top.is_some_and(is_structure))
    {
        opening = "}";
        closing = "{";
    } else if (name == "endif" && top == Some("if")) || (name == "endfor" && top == Some("for")) {
        structures.pop();
        opening = "}";
    }

    if let Some(pos) = first_word_idx {
        let force_quote = name == "else" && top == Some("guard");
        tokens[pos] = RawTwigTok::tag_name(&name, force_quote);
        mark_names(tokens, pos + 1, Some(&name));
    }
    (opening, closing)
}

fn mark_calls(tokens: &mut [RawTwigTok], kinds: &BTreeMap<String, Vec<&'static str>>) {
    if kinds.is_empty() || tokens.len() < 2 {
        return;
    }
    let mut previous: Option<String> = None;
    for pos in 0..tokens.len() - 1 {
        let text = tokens[pos].text.clone();
        if let Some(unit_stack) = kinds.get(&text) {
            if tokens[pos + 1].text == "("
                && (previous.as_deref() == Some("|")
                    || (unit_stack.last().copied() == Some("block")
                        && !matches!(previous.as_deref(), Some("." | "?."))))
            {
                tokens[pos] = RawTwigTok::name(&text);
            }
        }
        previous = Some(tokens[pos].text.clone());
    }
}

fn track_units(
    tokens: &[RawTwigTok],
    units: &mut Vec<(&'static str, String)>,
    kinds: &mut BTreeMap<String, Vec<&'static str>>,
) {
    let words: Vec<&RawTwigTok> = tokens
        .iter()
        .filter(|t| t.kind != TokenKind::Newline)
        .collect();
    if words.is_empty() {
        return;
    }
    let tag = words[0].logical_name();
    if matches!(tag, "block" | "macro")
        && words.len() > 1
        && (tag == "macro" || words.len() == 2)
    {
        let kind = if tag == "block" { "block" } else { "macro" };
        let name = words[1].logical_name().to_owned();
        units.push((kind, name.clone()));
        kinds.entry(name).or_default().push(kind);
    } else if matches!(tag, "endblock" | "endmacro") {
        let expected = if tag == "endblock" { "block" } else { "macro" };
        if units.last().is_some_and(|(k, _)| *k == expected) {
            let (_, name) = units.pop().unwrap();
            if let Some(entry) = kinds.get_mut(&name) {
                entry.pop();
                if entry.is_empty() {
                    kinds.remove(&name);
                }
            }
        }
    }
}

pub fn tokenize_twig(source: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut structures: Vec<&'static str> = Vec::new();
    let mut units: Vec<(&'static str, String)> = Vec::new();
    let mut kinds: BTreeMap<String, Vec<&'static str>> = BTreeMap::new();
    let mut pos = 0;

    while let Some((start, after_open, kind)) = find_opening(source, pos) {
        push_text_tokens(&source[pos..start], &mut out);
        pos = after_open;

        if kind == b'#' {
            let end = source[pos..]
                .find("#}")
                .map_or(source.len(), |rel| pos + rel + 2);
            out.push(RawTwigTok::comment(&source[start..end]).into_token());
            pos = end;
            continue;
        }

        if kind == b'%' {
            if let Some((word, word_start, word_end, open_end)) = match_verbatim_open(source, pos) {
                let end_match = find_verbatim_end(source, open_end, word);
                out.push(Token::new("{%"));
                for _ in 0..source[pos..word_start].matches('\n').count() {
                    out.push(Token::with_kind("\n", TokenKind::Newline));
                }
                out.push(RawTwigTok::tag_name(word, false).into_token());
                for _ in 0..source[word_end..open_end].matches('\n').count() {
                    out.push(Token::with_kind("\n", TokenKind::Newline));
                }
                out.push(Token::new(";"));
                let content_end = end_match.map_or(source.len(), |(s, _)| s);
                push_text_tokens(&source[open_end..content_end], &mut out);
                if let Some((es, ee)) = end_match {
                    let newlines = source[es..ee].matches('\n').count();
                    out.push(Token::new("{%"));
                    let end_word = if word == "verbatim" {
                        "endverbatim"
                    } else {
                        "endraw"
                    };
                    out.push(RawTwigTok::tag_name(end_word, false).into_token());
                    for _ in 0..newlines {
                        out.push(Token::with_kind("\n", TokenKind::Newline));
                    }
                    out.push(Token::new(";"));
                    pos = ee;
                } else {
                    pos = source.len();
                }
                continue;
            }
        }

        let mut lexer = ExpressionLexer::new(source, kind);
        let next_pos = lexer.read(pos);
        mark_calls(&mut lexer.tokens, &kinds);
        let (opening, closing) = if kind == b'{' {
            mark_names(&mut lexer.tokens, 0, None);
            ("{{", ";")
        } else {
            let pair = tag_tokens(&mut lexer.tokens, &mut structures);
            track_units(&lexer.tokens, &mut units, &mut kinds);
            pair
        };
        out.push(Token::new(opening));
        for tok in lexer.tokens {
            out.push(tok.into_token());
        }
        let Some(np) = next_pos else {
            return out;
        };
        out.push(Token::new(closing));
        pos = np;
    }

    push_text_tokens(&source[pos..], &mut out);
    out
}

// =========================================================================
// TwigStates (explicit state machine mirroring twig.py)
// =========================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TwigState {
    FirstToken,
    Global,
    BlockName,
    BlockHead,
    MacroName,
    MacroHead,
    MacroParams { depth: usize },
    EndTag,
}

fn logical_word(token: &Token) -> &str {
    if token.member_name {
        token
            .text
            .strip_prefix('\'')
            .and_then(|s| s.strip_suffix('\''))
            .unwrap_or(&token.text)
    } else {
        &token.text
    }
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    context.try_new_function("(template)");
    context.confirm_new_function();
    context.current_function.nloc = 0;
    context.current_function.token_count = 0;

    let mut state = TwigState::FirstToken;
    let mut template_has_code = false;
    let mut units: Vec<&'static str> = Vec::new();

    for token in tokens {
        if token.is_newline() {
            let _ = context.process_token_ref(&token);
            continue;
        }
        if token.is_comment() {
            // TwigReader.get_comment_from_token strips `{#` + leading `-`/`~`
            let mut stripped = token.clone();
            if let Some(rest) = token.text.strip_prefix("{#") {
                let inner = rest.trim_start_matches(['-', '~']);
                stripped.text = format!("//{inner}");
            }
            let _ = context.process_token_ref(&stripped);
            continue;
        }

        let Some(processed) = context.process_token_ref(&token) else {
            continue;
        };

        let mut reprocess = true;
        while reprocess {
            reprocess = false;
            let text = processed.text.as_str();
            let word = logical_word(&processed);
            let is_tag = processed.interpolation_delimiter;

            match state {
                TwigState::FirstToken => {
                    context.current_function.start_line =
                        context.current_line - processed.newline_count();
                    state = TwigState::Global;
                    reprocess = true;
                }
                TwigState::Global => {
                    if is_tag {
                        if units.is_empty() && is_code_tag(word) {
                            template_has_code = true;
                        }
                        if word == "block" {
                            state = TwigState::BlockName;
                        } else if word == "macro" {
                            state = TwigState::MacroName;
                        } else if matches!(word, "endblock" | "endmacro") {
                            let expected = if word == "endblock" { "block" } else { "macro" };
                            if units.last().copied() == Some(expected) {
                                state = TwigState::EndTag;
                            }
                        }
                    } else if text == "{{" && units.is_empty() {
                        template_has_code = true;
                    }
                }
                TwigState::BlockName => {
                    if word.chars().next().is_some_and(is_name_start) {
                        context.push_new_function(word);
                        units.push("block");
                        state = TwigState::BlockHead;
                    } else {
                        state = TwigState::Global;
                        reprocess = true;
                    }
                }
                TwigState::BlockHead => {
                    state = if text == ";" {
                        TwigState::Global
                    } else {
                        TwigState::EndTag
                    };
                }
                TwigState::MacroName => {
                    if word.chars().next().is_some_and(is_name_start) {
                        context.push_new_function(word);
                        units.push("macro");
                        state = TwigState::MacroHead;
                    } else {
                        state = TwigState::Global;
                        reprocess = true;
                    }
                }
                TwigState::MacroHead => {
                    if text == "(" {
                        state = TwigState::MacroParams { depth: 1 };
                    } else {
                        state = TwigState::Global;
                        reprocess = true;
                    }
                }
                TwigState::MacroParams { mut depth } => {
                    if text == ";" {
                        state = TwigState::Global;
                    } else {
                        if matches!(text, ")" | "]" | "}") {
                            depth = depth.saturating_sub(1);
                            if depth == 0 {
                                state = TwigState::Global;
                                continue;
                            }
                        }
                        if depth == 1 {
                            context.parameter(word, None);
                        }
                        if matches!(text, "(" | "[" | "{") {
                            depth += 1;
                        }
                        state = TwigState::MacroParams { depth };
                    }
                }
                TwigState::EndTag => {
                    if text == ";" {
                        units.pop();
                        context.end_of_function();
                        state = TwigState::Global;
                    }
                }
            }
        }
    }

    while units.pop().is_some() {
        context.end_of_function();
    }
    let has_outside = context
        .extensions
        .iter()
        .any(|extension| extension.name() == "outside");
    if context.current_function.name == "(template)" {
        if has_outside {
            // Outside::end_file calls end_of_function() right after analyze returns;
            // keep (template) active so Outside emits (template) and never emits *global*.
        } else if template_has_code {
            context.end_of_function();
        } else {
            context.current_function = context.global_pseudo_function.clone();
        }
    }
    Ok(())
}
