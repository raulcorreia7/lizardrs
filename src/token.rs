#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    Code,
    Comment,
    Whitespace,
    Newline,
    Preprocessor,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub text: String,
    pub kind: TokenKind,
    pub member_name: bool,
    pub optional: bool,
    pub ignored_condition: bool,
    pub space_before: bool,
}

impl Token {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            kind: TokenKind::Code,
            member_name: false,
            optional: false,
            ignored_condition: false,
            space_before: false,
        }
    }

    fn with_kind(text: impl Into<String>, kind: TokenKind) -> Self {
        Self {
            text: text.into(),
            kind,
            member_name: false,
            optional: false,
            ignored_condition: false,
            space_before: false,
        }
    }

    pub fn member(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            kind: TokenKind::Code,
            member_name: true,
            optional: false,
            ignored_condition: false,
            space_before: false,
        }
    }

    pub fn with_optional(mut self) -> Self {
        self.optional = true;
        self
    }

    pub fn with_ignored_condition(mut self) -> Self {
        self.ignored_condition = true;
        self
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn is_whitespace(&self) -> bool {
        self.kind == TokenKind::Whitespace
    }

    pub fn is_newline(&self) -> bool {
        self.kind == TokenKind::Newline
    }

    pub fn is_comment(&self) -> bool {
        self.kind == TokenKind::Comment
    }

    pub fn is_code(&self) -> bool {
        matches!(self.kind, TokenKind::Code | TokenKind::Preprocessor)
    }

    pub fn newline() -> Self {
        Self::with_kind("\n", TokenKind::Newline)
    }

    pub fn newline_count(&self) -> i64 {
        self.text.chars().filter(|character| *character == '\n').count() as i64
    }
}

#[derive(Clone, Copy, Debug)]
pub struct TokenizeOptions {
    pub c_comments: bool,
    pub hash_comments: bool,
    pub nested_comments: bool,
    pub macros: bool,
    pub triple_quotes: bool,
    pub backtick_strings: bool,
}

impl Default for TokenizeOptions {
    fn default() -> Self {
        Self {
            c_comments: true,
            hash_comments: false,
            nested_comments: false,
            macros: true,
            triple_quotes: false,
            backtick_strings: false,
        }
    }
}

pub fn tokenize(source: &str) -> Vec<Token> {
    tokenize_with_options(source, TokenizeOptions::default())
}

pub fn tokenize_c_like(source: &str) -> Vec<Token> {
    tokenize(source)
}

pub fn tokenize_script(source: &str) -> Vec<Token> {
    tokenize_with_options(
        source,
        TokenizeOptions {
            c_comments: false,
            hash_comments: true,
            nested_comments: false,
            macros: false,
            triple_quotes: true,
            backtick_strings: true,
        },
    )
}

pub fn tokenize_rust(source: &str) -> Vec<Token> {
    let mut tokens = tokenize_with_options(
        source,
        TokenizeOptions {
            nested_comments: true,
            macros: false,
            ..TokenizeOptions::default()
        },
    );
    mark_rust_closures(&mut tokens);
    tokens
}

fn mark_rust_closures(tokens: &mut [Token]) {
    let openers = [
        "(", "[", "{", ",", ";", ":", "=", "=>", "->", "&&", "||", "|", "move",
        "async", "return",
    ];
    let mut last: Option<String> = None;
    for token in tokens.iter_mut() {
        if token.is_whitespace() || token.is_newline() {
            continue;
        }
        if token.is_comment() {
            continue;
        }
        let original = token.text.clone();
        if original == "||" && last.as_deref().is_some_and(|last| openers.contains(&last)) {
            token.text = "|".to_owned();
        }
        last = Some(original);
    }
}

pub fn tokenize_with_options(source: &str, options: TokenizeOptions) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut position = 0;
    while position < source.len() {
        let rest = &source[position..];
        let character = rest.chars().next().expect("nonempty remainder");

        if character == '\n' || character == '\r' {
            let width = if character == '\r' && rest.starts_with("\r\n") {
                2
            } else {
                character.len_utf8()
            };
            tokens.push(Token::with_kind("\n", TokenKind::Newline));
            position += width;
            continue;
        }

        if options.c_comments && rest.starts_with("//") {
            let end = rest.find('\n').unwrap_or(rest.len());
            tokens.push(Token::with_kind(&rest[..end], TokenKind::Comment));
            position += end;
            continue;
        }

        if options.c_comments && rest.starts_with("/*") {
            let end = block_comment_end(rest, options.nested_comments);
            tokens.push(Token::with_kind(&rest[..end], TokenKind::Comment));
            position += end;
            continue;
        }

        if options.hash_comments && character == '#' {
            let end = rest.find('\n').unwrap_or(rest.len());
            tokens.push(Token::with_kind(&rest[..end], TokenKind::Comment));
            position += end;
            continue;
        }

        if options.macros && character == '#' {
            let mut end = 0;
            for (index, next) in rest.char_indices() {
                if next == '\n' {
                    let continued = rest[..index].chars().next_back() == Some('\\');
                    if !continued {
                        break;
                    }
                }
                end = index + next.len_utf8();
            }
            if end == 0 {
                end = rest.len();
            }
            tokens.push(Token::with_kind(&rest[..end], TokenKind::Preprocessor));
            position += end;
            continue;
        }

        if character.is_whitespace() {
            let end = rest
                .char_indices()
                .find_map(|(index, next)| {
                    (next == '\n' || next == '\r' || !next.is_whitespace()).then_some(index)
                })
                .unwrap_or(rest.len());
            tokens.push(Token::with_kind(&rest[..end], TokenKind::Whitespace));
            position += end;
            continue;
        }

        if let Some(end) = string_end(rest, options) {
            tokens.push(Token::new(&rest[..end]));
            position += end;
            continue;
        }

        if character.is_ascii_digit() {
            let end = rest
                .char_indices()
                .find_map(|(index, next)| {
                    (!(next.is_ascii_alphanumeric() || matches!(next, '_' | '.' | '\'')))
                        .then_some(index)
                })
                .unwrap_or(rest.len());
            tokens.push(Token::new(&rest[..end]));
            position += end;
            continue;
        }

        if is_identifier_start(character) {
            let end = rest
                .char_indices()
                .find_map(|(index, next)| (!is_identifier_continue(next)).then_some(index))
                .unwrap_or(rest.len());
            tokens.push(Token::new(&rest[..end]));
            position += end;
            continue;
        }

        let operator = OPERATORS
            .iter()
            .find(|operator| rest.starts_with(**operator))
            .copied()
            .unwrap_or_else(|| &rest[..character.len_utf8()]);
        tokens.push(Token::new(operator));
        position += operator.len();
    }
    mark_token_spacing(source, &mut tokens);
    tokens
}

fn mark_token_spacing(source: &str, tokens: &mut [Token]) {
    let mut position = 0;
    for token in tokens {
        let Some(relative) = source[position..].find(&token.text) else {
            continue;
        };
        let start = position + relative;
        token.space_before = source[..start]
            .chars()
            .next_back()
            .is_some_and(char::is_whitespace);
        position = start + token.text.len();
    }
}

fn block_comment_end(source: &str, nested: bool) -> usize {
    if !nested {
        return source
            .find("*/")
            .map(|index| index + 2)
            .unwrap_or(source.len());
    }
    let mut depth = 1;
    let mut position = 2;
    while position < source.len() && depth > 0 {
        let rest = &source[position..];
        if rest.starts_with("/*") {
            depth += 1;
            position += 2;
        } else if rest.starts_with("*/") {
            depth -= 1;
            position += 2;
        } else {
            position += rest.chars().next().expect("nonempty").len_utf8();
        }
    }
    position
}

fn string_end(source: &str, options: TokenizeOptions) -> Option<usize> {
    let first = source.chars().next()?;
    if first == '`' && !options.backtick_strings {
        return None;
    }
    if first != '"' && first != '\'' && first != '`' {
        return None;
    }
    if options.triple_quotes && source.len() >= 3 {
        let quote = &source[..first.len_utf8()];
        let delimiter = quote.repeat(3);
        if source.starts_with(&delimiter) {
            let start = delimiter.len();
            return Some(
                source[start..]
                    .find(&delimiter)
                    .map(|end| start + end + delimiter.len())
                    .unwrap_or(source.len()),
            );
        }
    }
    Some(delimited_string_end(source, first))
}

fn delimited_string_end(source: &str, delimiter: char) -> usize {
    let mut position = delimiter.len_utf8();
    while position < source.len() {
        let rest = &source[position..];
        let character = rest.chars().next().expect("nonempty");
        if character == '\\' {
            position += character.len_utf8();
            if position < source.len() {
                position += source[position..]
                    .chars()
                    .next()
                    .expect("nonempty")
                    .len_utf8();
            }
            continue;
        }
        position += character.len_utf8();
        if character == delimiter {
            return position;
        }
    }
    source.len()
}

fn is_identifier_start(character: char) -> bool {
    character.is_alphabetic() || character == '_' || character == '$'
}

fn is_identifier_continue(character: char) -> bool {
    character.is_alphanumeric() || character == '_' || character == '$'
}

const OPERATORS: &[&str] = &[
    "<<=", ">>=", "===", "!==", "...", "??=", "||", "&&", "??", "==", "!=", "<=", ">=",
    "->", "=>", "++", "--", "+=", "-=", "*=", "/=", "^=", "&=", "|=", ":=", "::", "**",
    "<<", ">>", "..", "+", "-", "*", "/", "%", "^", "&", "|", "<", ">", "=", "!", "?.", "?",
    ":", ".", ",", ";", "(", ")", "[", "]", "{", "}", "@", "#", "\\", "~",
];
