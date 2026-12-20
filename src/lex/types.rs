use crate::core::token_meta::{SoftKeyword, TokenKind};
use crate::lex::scan::count_newlines;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub text: String,
    pub kind: TokenKind,
    pub member_name: bool,
    pub soft_keyword: SoftKeyword,
    pub optional: bool,
    pub ignored_condition: bool,
    pub in_string: bool,
    pub space_before: bool,
    pub interpolation_tokens: Vec<Token>,
    pub interpolation_delimiter: bool,
}

impl Token {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            kind: TokenKind::Code,
            member_name: false,
            soft_keyword: SoftKeyword::None,
            optional: false,
            ignored_condition: false,
            in_string: false,
            space_before: false,
            interpolation_tokens: Vec::new(),
            interpolation_delimiter: false,
        }
    }

    pub(crate) fn with_kind(text: impl Into<String>, kind: TokenKind) -> Self {
        Self {
            text: text.into(),
            kind,
            member_name: false,
            soft_keyword: SoftKeyword::None,
            optional: false,
            ignored_condition: false,
            in_string: false,
            space_before: false,
            interpolation_tokens: Vec::new(),
            interpolation_delimiter: false,
        }
    }

    pub fn member(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            kind: TokenKind::Code,
            member_name: true,
            soft_keyword: SoftKeyword::None,
            optional: false,
            ignored_condition: false,
            in_string: false,
            space_before: false,
            interpolation_tokens: Vec::new(),
            interpolation_delimiter: false,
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

    pub fn with_in_string(mut self) -> Self {
        self.in_string = true;
        self
    }

    pub fn with_interpolation_delimiter(mut self) -> Self {
        self.interpolation_delimiter = true;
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

    #[inline]
    pub fn is_code(&self) -> bool {
        self.kind.is_code()
    }

    pub fn newline() -> Self {
        Self::with_kind("\n", TokenKind::Newline)
    }

    pub fn jsx_markup(text: impl Into<String>) -> Self {
        Self::with_kind(text, TokenKind::JsxMarkup)
    }

    pub fn jsx_child_brace() -> Self {
        Self::with_kind("{", TokenKind::JsxChildBrace)
    }

    pub fn jsx_child_brace_close() -> Self {
        Self::with_kind("}", TokenKind::JsxChildBraceClose)
    }

    pub fn jsx_attribute_end() -> Self {
        Self::with_kind(";", TokenKind::JsxAttributeEnd)
    }

    #[inline]
    pub fn newline_count(&self) -> i64 {
        count_newlines(self.text.as_bytes()) as i64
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
    pub regex_literals: bool,
    pub plain_templates: bool,
    pub jsx_regex: bool,
    pub collapse_shift_operators: bool,
    pub javascript_numbers: bool,
    pub c_family: bool,
    pub cpp_raw_strings: bool,
    pub wildcard_type_arguments: bool,
    pub ruby_regex: bool,
    pub ruby_interpolation: bool,
    pub plsql: bool,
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
            regex_literals: false,
            plain_templates: false,
            jsx_regex: false,
            collapse_shift_operators: false,
            javascript_numbers: false,
            c_family: false,
            cpp_raw_strings: false,
            wildcard_type_arguments: false,
            ruby_regex: false,
            ruby_interpolation: false,
            plsql: false,
        }
    }
}

pub(crate) fn is_identifier_start(character: char) -> bool {
    character.is_alphabetic() || character == '_' || character == '$'
}

pub(crate) fn is_identifier_continue(character: char) -> bool {
    character.is_alphanumeric() || character == '_' || character == '$'
}

pub(crate) fn previous_code_index(tokens: &[Token], before: usize) -> Option<usize> {
    (0..before).rev().find(|index| {
        tokens[*index].is_code()
            && !tokens[*index].text.trim().is_empty()
            && tokens[*index].text != "\u{feff}"
    })
}

pub(crate) fn regex_end(source: &str) -> Option<usize> {
    if !source.starts_with('/') {
        return None;
    }
    let mut escaped = false;
    let mut character_class = false;
    let mut position = 1;
    while position < source.len() {
        let character = source[position..].chars().next()?;
        if matches!(character, '\n' | '\r') {
            return None;
        }
        if escaped {
            escaped = false;
            position += character.len_utf8();
            continue;
        }
        if character == '\\' {
            escaped = true;
            position += 1;
            continue;
        }
        if character == '[' {
            character_class = true;
            position += 1;
            continue;
        }
        if character == ']' {
            character_class = false;
            position += 1;
            continue;
        }
        if character == '/' && !character_class {
            position += 1;
            while position < source.len() {
                let flag = source[position..].chars().next()?;
                if !flag.is_ascii_alphabetic() {
                    break;
                }
                position += flag.len_utf8();
            }
            return Some(position);
        }
        position += character.len_utf8();
    }
    None
}
