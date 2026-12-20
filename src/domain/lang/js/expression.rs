use crate::lex::{Token, TokenKind};

/// Words that still need an operand, so a line break after them continues.
pub fn is_operand_word(token: &str) -> bool {
    matches!(
        token,
        "in" | "instanceof"
            | "typeof"
            | "new"
            | "await"
            | "void"
            | "delete"
            | "yield"
            | "of"
            | "as"
            | "satisfies"
            | "keyof"
    )
}

/// Expression-opening keywords from `js_style_regex_context._EXPRESSION_KEYWORDS`.
pub fn is_regex_expression_keyword(token: &str) -> bool {
    matches!(
        token,
        "return"
            | "typeof"
            | "instanceof"
            | "in"
            | "new"
            | "delete"
            | "void"
            | "throw"
            | "case"
            | "do"
            | "else"
            | "yield"
    )
}

pub fn is_declaration_expression_prefix(token: &str) -> bool {
    !matches!(token, "as" | "satisfies" | "keyof")
        && (is_regex_expression_keyword(token) || is_operand_word(token) || token == "default")
}

/// Rich per-token semantic tags matching Python's `str` subclass markers in JS/TS/JSX/TSX.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct JsTokenFlags {
    pub member_name: bool,
    pub optional: bool,
    pub mapped_question: bool,
    pub conditional_colon: bool,
    pub ends_arrow_body: bool,
    pub return_type_colon: bool,
    pub arrow_param_open: bool,
    pub arrow_type_param: bool,
    pub constructor_type_open: bool,
    pub type_arg_end: bool,
    pub jsx_markup: bool,
    pub jsx_child_brace: bool,
    pub jsx_attribute_end: bool,
    pub func_call_paren: bool,
}

#[derive(Clone, Debug)]
pub struct JsToken {
    pub text: String,
    pub kind: TokenKind,
    pub flags: JsTokenFlags,
    pub raw_optional: bool,
    pub ignored_condition: bool,
    pub space_before: bool,
    pub interpolation_tokens: Vec<Token>,
}

impl JsToken {
    pub fn from_owned(token: Token) -> Self {
        Self {
            kind: token.kind,
            flags: JsTokenFlags {
                member_name: token.member_name,
                optional: token.optional,
                jsx_markup: token.kind == TokenKind::JsxMarkup,
                jsx_child_brace: token.kind == TokenKind::JsxChildBrace,
                jsx_attribute_end: token.kind == TokenKind::JsxAttributeEnd,
                ..JsTokenFlags::default()
            },
            raw_optional: token.optional,
            ignored_condition: token.ignored_condition,
            space_before: token.space_before,
            text: token.text,
            interpolation_tokens: token.interpolation_tokens,
        }
    }

    pub fn to_token(&self) -> Token {
        Token {
            text: self.text.clone(),
            kind: self.kind,
            member_name: self.flags.member_name
                || self.flags.mapped_question
                || self.flags.arrow_type_param,
            soft_keyword: crate::lex::SoftKeyword::None,
            optional: self.flags.optional || self.raw_optional,
            ignored_condition: self.ignored_condition,
            in_string: false,
            space_before: self.space_before,
            interpolation_tokens: self.interpolation_tokens.clone(),
            interpolation_delimiter: false,
        }
    }

    pub fn is_comment(&self) -> bool {
        self.kind == TokenKind::Comment
            || self.text.starts_with("//")
            || self.text.starts_with("/*")
    }

    pub fn is_whitespace(&self) -> bool {
        self.kind == TokenKind::Whitespace
            || self.kind == TokenKind::Newline
            || self.text.chars().all(char::is_whitespace)
    }

    pub fn is_newline(&self) -> bool {
        self.kind == TokenKind::Newline || self.text == "\n"
    }

    pub fn has_newline(&self) -> bool {
        self.text.contains('\n')
    }
}

pub fn is_js_identifier(token: &str) -> bool {
    let mut chars = token.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_alphabetic() || first == '_' || first == '$') {
        return false;
    }
    chars.all(|c| c.is_alphanumeric() || c == '_' || c == '$')
}

pub fn is_python_identifier_or_dollar(token: &str) -> bool {
    is_js_identifier(token)
}

pub fn is_identifier_loose(token: &str) -> bool {
    let Some(first) = token.chars().next() else {
        return false;
    };
    first.is_alphabetic()
        || first == '_'
        || first == '$'
        || (!first.is_ascii() && !first.is_whitespace())
}

/// Whether an expression may end with this token (JavaScript ASI).
pub fn ends_expression(text: &str, type_arg_end: bool) -> bool {
    let Some(first) = text.chars().next() else {
        return false;
    };
    if first.is_alphanumeric() || matches!(first, '_' | '$' | '#' | '\'' | '"' | '`') {
        return !is_operand_word(text);
    }
    matches!(text, ")" | "]" | "}" | "++" | "--")
        || (first == '/' && text.len() > 2)
        || (first == '>' && type_arg_end)
        || (first == '<'
            && text.ends_with('>')
            && (text.contains("</") || text.ends_with("/>") || type_arg_end))
}

/// Whether this line-start token cannot continue the previous line.
pub fn starts_statement(text: &str) -> bool {
    let Some(first) = text.chars().next() else {
        return false;
    };
    if first.is_alphanumeric() || matches!(first, '_' | '$' | '#' | '\'' | '"') {
        return !matches!(text, "in" | "instanceof");
    }
    matches!(text, "++" | "--" | "!" | "~" | "{" | "@" | "}" | ")" | "]")
}

pub fn parameter_group(prefix: Option<&str>, prefix_type_arg_end: bool) -> bool {
    let Some(prefix) = prefix else {
        return true;
    };
    if prefix.is_empty() {
        return true;
    }
    matches!(prefix, "return" | "yield" | "await" | "async")
        || (!ends_expression(prefix, prefix_type_arg_end) && !matches!(prefix, "." | "?." | "new"))
}
