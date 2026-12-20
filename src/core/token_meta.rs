/// Lexical classification of a source token (1 byte).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TokenKind {
    Code = 0,
    Regex = 1,
    Comment = 2,
    Whitespace = 3,
    Newline = 4,
    Preprocessor = 5,
    JsxMarkup = 6,
    JsxChildBrace = 7,
    JsxChildBraceClose = 8,
    JsxAttributeEnd = 9,
}

impl TokenKind {
    #[inline]
    pub const fn is_code(self) -> bool {
        matches!(
            self,
            Self::Code
                | Self::Regex
                | Self::Preprocessor
                | Self::JsxMarkup
                | Self::JsxChildBrace
                | Self::JsxChildBraceClose
                | Self::JsxAttributeEnd
        )
    }
}

/// Context-sensitive soft keyword classification (1 byte).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum SoftKeyword {
    #[default]
    None = 0,
    Match = 1,
    Case = 2,
}

/// Recorded code token retained on `FileInfo` / `FunctionInfo` only when an extension
/// requests token streams (`Extension::needs_tokens() == true`).
#[derive(Clone, Debug)]
pub struct SourceToken {
    pub text: String,
    pub line: i64,
    pub member_name: bool,
    pub soft_keyword: SoftKeyword,
    pub optional: bool,
    pub ignored_condition: bool,
    pub indent: usize,
    pub space_before: bool,
    pub formal_end: bool,
    pub jsx_markup: bool,
    pub jsx_child_brace: bool,
    pub jsx_attribute_end: bool,
}
