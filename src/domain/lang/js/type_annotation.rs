use crate::domain::context::AnalysisContext;

use super::expression::{
    is_identifier_loose, is_operand_word, is_python_identifier_or_dollar, starts_statement,
    JsToken,
};

pub fn is_type_expression_prefix(token: &str) -> bool {
    is_operand_word(token)
        || matches!(
            token,
            "return"
                | "throw"
                | "case"
                | "default"
                | "else"
                | "do"
                | "function"
                | "const"
                | "let"
                | "var"
                | "export"
                | "async"
                | "extends"
        )
}

pub fn is_non_type_operator(token: &str) -> bool {
    matches!(
        token,
        "+" | "*"
            | "/"
            | "%"
            | "**"
            | "&&"
            | "||"
            | "??"
            | "++"
            | "--"
            | "!"
            | "=="
            | "!="
            | "==="
            | "!=="
            | "<="
            | ">="
            | "<<="
            | ">>="
            | "^"
    )
}

fn is_type_separator(token: &str) -> bool {
    matches!(token, "<" | ">" | "," | "|" | "&")
}

fn is_type_prefix(token: &str) -> bool {
    matches!(
        token,
        "<" | "," | "." | "|" | "&" | "keyof" | "readonly"
    )
}

fn is_statements_only(token: &str) -> bool {
    matches!(
        token,
        "if" | "else"
            | "for"
            | "while"
            | "do"
            | "switch"
            | "case"
            | "default"
            | "try"
            | "catch"
            | "finally"
            | "break"
            | "continue"
            | "return"
            | "throw"
            | "debugger"
            | "const"
            | "var"
            | "export"
            | ")"
            | "]"
            | "}"
    )
}

pub fn is_non_generic_type(token: &str) -> bool {
    matches!(
        token,
        "any"
            | "unknown"
            | "never"
            | "number"
            | "bigint"
            | "boolean"
            | "string"
            | "symbol"
            | "object"
            | "void"
            | "undefined"
            | "null"
            | "this"
            | "true"
            | "false"
    )
}

pub fn can_take_type_arguments(previous: Option<&str>, prev_jsx_markup: bool) -> bool {
    let Some(prev) = previous else {
        return false;
    };
    if prev.is_empty() {
        return false;
    }
    if matches!(prev, ")" | "]" | "!") {
        return true;
    }
    !is_type_expression_prefix(prev)
        && !prev_jsx_markup
        && prev
            .chars()
            .next()
            .is_some_and(|c| c.is_alphabetic() || matches!(c, '_' | '$' | '#'))
}

pub fn packed_type_arguments(token: &str, jsx_markup: bool) -> bool {
    if jsx_markup || token.len() <= 2 || !token.starts_with('<') || !token.ends_with('>') {
        return false;
    }
    token[1..].chars().next().is_some_and(char::is_alphabetic)
}

pub fn followed_by_new_statement(tokens: &[JsToken], simple_type_arguments: bool) -> bool {
    let mut newline = false;
    for tok in tokens {
        if tok.is_whitespace() || tok.is_comment() {
            newline |= tok.has_newline();
        } else {
            if !newline {
                return false;
            }
            if !simple_type_arguments {
                return is_statements_only(&tok.text);
            }
            return starts_statement(&tok.text);
        }
    }
    false
}

fn type_bracket_closer(token: &str) -> Option<&'static str> {
    match token {
        "(" => Some(")"),
        "[" => Some("]"),
        "{" | "${" => Some("}"),
        "<" => Some(">"),
        _ => None,
    }
}

fn is_type_closer(token: &str) -> bool {
    matches!(token, ")" | "]" | "}" | ">")
}

fn is_annotation_end_token(token: &str) -> bool {
    matches!(
        token,
        "=" | ";"
            | ")"
            | "]"
            | "}"
            | ","
            | "=>"
            | "||"
            | "&&"
            | "??"
            | "?"
            | ":"
            | "+"
            | "-"
            | "*"
            | "/"
            | "%"
            | "**"
            | "=="
            | "==="
            | "!="
            | "!=="
            | ">"
            | ">="
            | "<="
            | "instanceof"
            | "in"
            | "^"
    )
}

/// Exact port of Python `TypeScriptTypeAnnotationStates`.
#[derive(Clone, Debug)]
pub struct TypeAnnotationState {
    pub chained_assertions: bool,
    pub property_arrow_return: bool,
    pub return_annotation: bool,
    pub runtime_assertion: bool,
    pub saved_token: Option<JsToken>,
    pub brackets: Vec<&'static str>,
    pub expect_type: bool,
    pub function_arrow: bool,
    pub parenthesis_first: Option<String>,
    pub parenthesis_parameter_type: bool,
    pub conditional_type: bool,
    pub conditional_questions: usize,
    pub line_break: bool,
    pub closed_type: bool,
    pub qualified_type: bool,
    pub reference_parenthesis: bool,
    pub abstract_constructor_prefix: bool,
    pub abstract_member: bool,
    pub class_field: bool,
    pub constructor_field: bool,
    pub class_member: bool,
    pub discard_signature: bool,
    pub forgiven: bool,
    pub assertion_predicate: bool,
    pub last_token: Option<String>,
}

impl TypeAnnotationState {
    pub fn new(
        chained_assertions: bool,
        property_arrow_return: bool,
        return_annotation: bool,
        runtime_assertion: bool,
    ) -> Self {
        Self {
            chained_assertions,
            property_arrow_return,
            return_annotation,
            runtime_assertion,
            saved_token: None,
            brackets: Vec::new(),
            expect_type: true,
            function_arrow: false,
            parenthesis_first: None,
            parenthesis_parameter_type: false,
            conditional_type: false,
            conditional_questions: 0,
            line_break: false,
            closed_type: false,
            qualified_type: false,
            reference_parenthesis: false,
            abstract_constructor_prefix: false,
            abstract_member: false,
            class_field: false,
            constructor_field: false,
            class_member: false,
            discard_signature: false,
            forgiven: false,
            assertion_predicate: false,
            last_token: None,
        }
    }

    pub fn in_type_literal(&self) -> bool {
        self.brackets.contains(&"}")
    }

    pub fn owns_return_type_question(&self) -> bool {
        self.property_arrow_return && (!self.brackets.is_empty() || self.conditional_type)
    }

    pub fn accepts_type_arguments(&self) -> bool {
        self.brackets.is_empty() && (self.expect_type || !self.closed_type)
    }

    pub fn has_complete_type(&self) -> bool {
        !(self.expect_type
            || self.conditional_type
            || self.conditional_questions > 0
            || self.qualified_type)
    }

    pub fn can_end_class_field(&self) -> bool {
        (self.constructor_field || self.runtime_assertion)
            && self.brackets.is_empty()
            && self.has_complete_type()
    }

    pub fn ends_before_line(&self, token: &str) -> bool {
        if !self.brackets.is_empty() || self.expect_type {
            return false;
        }
        if token == "extends" || (!self.runtime_assertion && matches!(token, "is" | "as")) {
            return self.can_end_class_field();
        }
        if self.runtime_assertion
            && (self.qualified_type
                || (self.last_token.as_deref() == Some("abstract") && token == "new"))
        {
            return false;
        }
        starts_statement(token)
    }

    pub fn mismatched_closer(&self, token: &str) -> bool {
        !self.brackets.is_empty()
            && is_type_closer(token)
            && self.brackets.last().copied() != Some(token)
    }

    fn return_type_token(&mut self, tok: &JsToken, newline: bool) -> (bool, bool) {
        let text = tok.text.as_str();
        if self.qualified_type && is_python_identifier_or_dollar(text) {
            self.qualified_type = false;
            self.expect_type = false;
            return (true, false);
        }
        if self.last_token.as_deref() == Some("asserts")
            && !newline
            && text != "is"
            && (text == "\\" || is_python_identifier_or_dollar(text))
        {
            self.assertion_predicate = true;
            self.expect_type = false;
            return (true, false);
        }
        if newline
            && self.class_member
            && !self.expect_type
            && !self.conditional_type
            && self.conditional_questions == 0
            && (matches!(text, "[" | "as" | "extends" | "\\")
                || (text == "is" && !self.assertion_predicate)
                || text.chars().next().is_some_and(|c| !c.is_ascii()))
        {
            self.saved_token = Some(tok.clone());
            return (true, true);
        }
        if text == "is" {
            self.assertion_predicate = false;
            self.expect_type = !self.expect_type
                || matches!(
                    self.last_token.as_deref(),
                    Some("keyof" | "infer" | "readonly" | "unique")
                );
            return (true, false);
        }
        if text == "as" && self.expect_type {
            self.expect_type = false;
            return (true, false);
        }
        (false, false)
    }

    /// Process one token; returns `true` when this type annotation state machine returns.
    pub fn step(&mut self, tok: &JsToken, mut context: Option<&mut AnalysisContext>) -> bool {
        let finished = self.step_inner(tok, context.as_deref_mut());
        self.last_token = Some(tok.text.clone());
        finished
    }

    fn step_inner(&mut self, tok: &JsToken, mut context: Option<&mut AnalysisContext>) -> bool {
        let text = tok.text.as_str();
        if tok.is_whitespace() {
            self.line_break |= tok.has_newline();
            return false;
        }
        let newline = self.line_break || context.as_ref().is_some_and(|c| c.newline);
        if self.discard_signature
            && context.as_ref().is_some_and(|c| c.forgive)
            && (!self.brackets.is_empty() || self.expect_type || !newline || text == ";")
        {
            self.forgiven = true;
        }
        self.line_break = false;

        if text == "new"
            && self.brackets.is_empty()
            && self.last_token.as_deref() == Some("abstract")
            && self.abstract_constructor_prefix
        {
            self.abstract_constructor_prefix = false;
            self.expect_type = !self.abstract_member;
            return false;
        }

        // In Rust AnalysisContext, `finish_code_token` already skipped add_condition(1) when
        // `token.optional || token.member_name || token.ignored_condition`. Only undo +1 if it
        // WAS counted (i.e. not marked optional/member_name/ignored_condition when fed to context).
        if text == "?"
            && context.is_some()
            && (tok.flags.optional
                || (self.return_annotation
                    && (!self.brackets.is_empty() || self.conditional_type)))
            && !tok.flags.member_name
        {
            let already_skipped_by_context =
                tok.flags.optional || tok.raw_optional || tok.flags.member_name || tok.ignored_condition;
            if !already_skipped_by_context {
                if let Some(ctx) = context.as_deref_mut() {
                    ctx.add_condition(-1);
                }
            }
        }

        if newline
            && self.brackets.is_empty()
            && !self.return_annotation
            && matches!(text, "is" | "as" | "extends" | "[")
            && self.class_member
            && !self.expect_type
            && !self.qualified_type
            && !self.conditional_type
            && self.conditional_questions == 0
        {
            self.saved_token = Some(tok.clone());
            return true;
        }

        if !self.brackets.is_empty() {
            if self.brackets.len() == 1 {
                if self.parenthesis_first.is_none() {
                    let first = text.chars().next();
                    if first.is_some_and(|c| matches!(c, '"' | '\'' | '`' | '<') || c.is_ascii_digit())
                        || matches!(text, "-" | "true" | "false" | "null")
                    {
                        self.parenthesis_first = Some("(".to_owned());
                    } else {
                        self.parenthesis_first = Some(text.to_owned());
                    }
                } else if self.brackets.last().copied() == Some(")") {
                    if text == ":" {
                        self.parenthesis_parameter_type = true;
                    } else if !self.parenthesis_parameter_type
                        && (matches!(text, "|" | "&" | "[" | "." | "extends")
                            || text.starts_with('<')
                            || (matches!(
                                self.parenthesis_first.as_deref(),
                                Some("keyof" | "typeof" | "readonly" | "unique" | "infer")
                            ) && is_python_identifier_or_dollar(text)))
                    {
                        self.parenthesis_first = Some("(".to_owned());
                    }
                }
            }
            if let Some(closer) = type_bracket_closer(text) {
                self.brackets.push(closer);
            } else if self.brackets.last().copied() == Some(text) {
                self.brackets.pop();
                if self.brackets.is_empty() {
                    self.expect_type = false;
                    self.closed_type = text != ")" || !self.reference_parenthesis;
                    self.qualified_type = false;
                    self.function_arrow = text == ")"
                        && !self.reference_parenthesis
                        && self.parenthesis_first.as_deref() != Some("(");
                }
            }
            return false;
        }

        if self.return_annotation {
            let (handled, returned) = self.return_type_token(tok, newline);
            if handled {
                return returned;
            }
        }

        if self.qualified_type && self.chained_assertions && is_python_identifier_or_dollar(text) {
            self.qualified_type = false;
            return false;
        }

        if newline && self.ends_before_line(text) {
            self.saved_token = Some(tok.clone());
            return true;
        }

        if text == "extends" {
            self.conditional_type = true;
        }
        if text == "?" && self.conditional_type {
            self.conditional_type = false;
            self.conditional_questions += 1;
            self.expect_type = true;
        } else if text == ":" && self.conditional_questions > 0 {
            self.conditional_questions -= 1;
            self.expect_type = true;
        } else if text == "=>" && self.function_arrow {
            self.function_arrow = false;
            self.expect_type = true;
        } else if text == "-" && self.expect_type {
            return false;
        } else if text == "satisfies"
            && (self.chained_assertions || self.runtime_assertion)
            && !self.expect_type
        {
            self.expect_type = true;
            self.function_arrow = false;
        } else if is_annotation_end_token(text)
            || (text == "{" && !self.expect_type)
            || (text == "<" && !self.accepts_type_arguments())
        {
            self.saved_token = Some(tok.clone());
            return true;
        } else if let Some(closer) = type_bracket_closer(text) {
            if self.class_field && text == "(" && self.last_token.as_deref() == Some("new") {
                self.constructor_field = true;
            }
            self.reference_parenthesis = text == "("
                && !self.expect_type
                && !self.closed_type
                && (self.return_annotation || self.last_token.as_deref() != Some("new"));
            self.brackets.push(closer);
            self.parenthesis_first = if text == "(" {
                None
            } else {
                Some(text.to_owned())
            };
            self.parenthesis_parameter_type = false;
            self.function_arrow = false;
        } else {
            if text == "abstract" {
                self.abstract_constructor_prefix = self.expect_type
                    && !matches!(
                        self.last_token.as_deref(),
                        Some("typeof" | "keyof" | "readonly" | "unique" | "infer")
                    );
            }
            let first = text.chars().next();
            self.closed_type = !self.qualified_type
                && (is_non_generic_type(text)
                    || first.is_some_and(|c| matches!(c, '"' | '\'' | '`') || c.is_ascii_digit())
                    || (first == Some('<') && text.ends_with('>')));
            self.qualified_type = text == ".";
            self.expect_type = matches!(
                text,
                "|" | "&"
                    | "keyof"
                    | "typeof"
                    | "readonly"
                    | "unique"
                    | "infer"
                    | "extends"
                    | "is"
                    | "in"
                    | "as"
            );
            self.function_arrow = false;
        }
        false
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AliasPhase {
    Name,
    NameParts,
    AfterName,
    TypeParameters,
    Body,
}

/// Exact port of Python `TypeAliasContext`.
#[derive(Clone, Debug)]
pub struct TypeAliasContext {
    phase: AliasPhase,
    pub in_body: bool,
    br_count: usize,
    inner: TypeAnnotationState,
}

impl TypeAliasContext {
    pub fn new() -> Self {
        Self {
            phase: AliasPhase::Name,
            in_body: false,
            br_count: 0,
            inner: TypeAnnotationState::new(false, false, false, false),
        }
    }

    /// Returns `true` when finished.
    pub fn step(&mut self, tok: &JsToken) -> bool {
        let mut effective = tok.clone();
        if effective.is_comment() {
            if !effective.has_newline() {
                return false;
            }
            effective.text = "\n".to_owned();
            effective.kind = crate::lex::TokenKind::Newline;
        }
        let text = effective.text.as_str();
        match self.phase {
            AliasPhase::Name => {
                if effective.is_whitespace() {
                    if effective.has_newline() {
                        return true;
                    }
                } else if text == "\\" || is_identifier_loose(text) {
                    self.phase = AliasPhase::NameParts;
                } else {
                    return true;
                }
                false
            }
            AliasPhase::NameParts => {
                if text.chars().next().is_some_and(|c| c.is_ascii_digit())
                    || matches!(text, "\\" | "{" | "}")
                    || is_identifier_loose(text)
                {
                    return false;
                }
                self.phase = AliasPhase::AfterName;
                self.step_after_name(&effective)
            }
            AliasPhase::AfterName => self.step_after_name(&effective),
            AliasPhase::TypeParameters => {
                if text == "<" {
                    self.br_count += 1;
                } else if text == ">" {
                    self.br_count = self.br_count.saturating_sub(1);
                    if self.br_count == 0 {
                        self.phase = AliasPhase::AfterName;
                    }
                }
                false
            }
            AliasPhase::Body => self.inner.step(&effective, None),
        }
    }

    fn step_after_name(&mut self, tok: &JsToken) -> bool {
        let text = tok.text.as_str();
        if text == "=" {
            self.in_body = true;
            self.phase = AliasPhase::Body;
            false
        } else if text == "<" {
            self.br_count = 1;
            self.phase = AliasPhase::TypeParameters;
            false
        } else if tok.is_whitespace()
            || (text.starts_with('<') && packed_type_arguments(text, tok.flags.jsx_markup))
        {
            false
        } else {
            true
        }
    }
}

/// Exact port of Python `TypeArguments`.
#[derive(Clone, Debug)]
pub struct TypeArguments {
    argument: Option<TypeAnnotationState>,
    previous: String,
    pub simple: bool,
}

impl TypeArguments {
    pub fn new() -> Self {
        Self {
            argument: Some(TypeAnnotationState::new(false, false, false, false)),
            previous: "<".to_owned(),
            simple: true,
        }
    }

    /// Returns `(keep_alive, closed)`.
    pub fn step(&mut self, tok: &JsToken) -> (bool, bool) {
        if tok.is_comment() {
            return (true, false);
        }
        let text = tok.text.as_str();
        if is_non_type_operator(text) || tok.flags.jsx_markup {
            return (false, false);
        }
        if self.simple {
            self.simple = simple_type_token(&self.previous, tok);
        }
        self.previous.clear();
        self.previous.push_str(text);

        if self.argument.is_none() {
            if text == ">" {
                return (false, true);
            }
            self.argument = Some(TypeAnnotationState::new(false, false, false, false));
        }
        let arg = self.argument.as_mut().expect("just set");
        if arg.mismatched_closer(text) {
            return (false, false);
        }
        if arg.step(tok, None) {
            let complete = arg.has_complete_type();
            if text == "," && complete {
                self.argument = None;
            } else {
                return (false, text == ">" && complete);
            }
        }
        (true, false)
    }
}

fn simple_type_token(previous: &str, tok: &JsToken) -> bool {
    let text = tok.text.as_str();
    if text == "super" {
        return false;
    }
    if previous == "[" {
        return text == "]";
    }
    if is_type_separator(text) || text == "[" {
        return true;
    }
    if text == "." {
        return is_python_identifier_or_dollar(previous) && !is_non_generic_type(previous);
    }
    let Some(first) = text.chars().next() else {
        return false;
    };
    if first == '<' && packed_type_arguments(text, tok.flags.jsx_markup) {
        return true;
    }
    if previous == "typeof" {
        return !is_type_expression_prefix(text) && is_python_identifier_or_dollar(text);
    }
    (previous == "-" && first.is_ascii_digit())
        || (is_type_prefix(previous)
            && (matches!(first, '\'' | '"' | '-')
                || first.is_ascii_digit()
                || (first == '`' && !text.contains("${"))
                || is_python_identifier_or_dollar(text)))
}
