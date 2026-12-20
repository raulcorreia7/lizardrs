use crate::core::model::{FileInfo, SourceToken};
use crate::domain::context::AnalysisContext;
use crate::domain::ext::{Column, Extension};
use crate::lex::{SoftKeyword, Token};

pub struct NestingDepth {
    modified: bool,
    modified_before_nd: bool,
}

impl NestingDepth {
    pub fn new(modified: bool, modified_before_nd: bool) -> Self {
        Self {
            modified,
            modified_before_nd,
        }
    }
}

impl Extension for NestingDepth {
    fn name(&self) -> &str {
        "nd"
    }

    fn needs_tokens(&self) -> bool {
        true
    }

    fn preprocess_tokens(&self, tokens: Vec<Token>, context: &mut AnalysisContext) -> Vec<Token> {
        normalize_language_tokens(tokens, context)
    }

    fn process_file(&self, file: &mut FileInfo) {
        let languages = &file.language_names;
        for function in &mut file.function_list {
            function.max_nesting_depth = nesting_depth(
                &function.tokens,
                languages,
                self.modified,
                self.modified_before_nd,
            );
        }
    }

    fn columns(&self) -> Vec<Column> {
        vec![
            Column::new("max_nesting_depth")
                .caption("  ND  ")
                .average_caption(" Avg.ND "),
        ]
    }
}

pub(crate) fn normalize_language_tokens(
    tokens: Vec<Token>,
    context: &AnalysisContext,
) -> Vec<Token> {
    let php = context.language_names.iter().any(|name| name == "php");
    let kotlin = context.language_names.iter().any(|name| name == "kotlin");
    let scala = context.language_names.iter().any(|name| name == "scala");
    let mut tokens = tokens;
    if php {
        tokens = normalize_php_questions(tokens);
    }
    if kotlin {
        tokens = normalize_kotlin_tokens(tokens);
    }
    if scala {
        normalize_scala_members(&mut tokens);
    }
    tokens
}

fn normalize_scala_members(tokens: &mut [Token]) {
    const MEMBERS: &[&str] = &[
        "else", "elif", "do", "repeat", "switch", "case", "try", "except", "finally", "with",
        "break", "continue", "goto", "foreach", "def", "if", "for", "while", "catch", "&&", "||",
    ];
    let mut after_def = false;
    for token in tokens {
        if token.is_whitespace() || token.is_newline() || token.is_comment() {
            continue;
        }
        if after_def {
            if MEMBERS.contains(&token.text.as_str()) {
                token.member_name = true;
            }
            after_def = false;
        }
        if token.text == "def" {
            after_def = true;
        }
    }
}

fn normalize_php_questions(tokens: Vec<Token>) -> Vec<Token> {
    let mut result = Vec::with_capacity(tokens.len());
    let mut tokens = tokens.into_iter().peekable();
    while let Some(mut token) = tokens.next() {
        match token.text.as_str() {
            "?" if tokens.peek().is_some_and(|next| next.text == "->") => {
                token.text = "?->".to_owned();
                tokens.next();
            }
            "?" if tokens.peek().is_some_and(|next| next.text == ":") => {
                token.text = "?:".to_owned();
                tokens.next();
            }
            _ => {}
        }
        result.push(token);
    }
    result
}

fn normalize_kotlin_tokens(tokens: Vec<Token>) -> Vec<Token> {
    let mut tokens = tokens;
    clear_kotlin_range_members(&mut tokens);
    let mut result = Vec::with_capacity(tokens.len());
    let mut tokens = tokens.into_iter().peekable();
    while let Some(mut token) = tokens.next() {
        if let Some(parts) = kotlin_numeric_parts(&token.text) {
            let mut parts = parts.into_iter();
            let mut first_token = token;
            first_token.text = parts.next().expect("numeric token has a first part");
            result.push(first_token);
            result.extend(parts.map(Token::new));
            continue;
        }
        let replacement = match token.text.as_str() {
            "*=" => Some(("*", "=")),
            "/=" => Some(("/", "=")),
            ".." => Some((".", ".")),
            _ => None,
        };
        if let Some((first, second)) = replacement {
            let mut first_token = token;
            first_token.text = first.to_owned();
            result.push(first_token);
            result.push(Token::new(second));
            continue;
        }
        if is_identifier(&token.text)
            && tokens
                .peek()
                .is_some_and(|next| next.text == "?" && !next.space_before)
        {
            token.text.push('?');
            tokens.next();
            result.push(token);
            continue;
        }
        if is_identifier(&token.text)
            && tokens
                .peek()
                .is_some_and(|next| next.text == "!" && !next.space_before)
        {
            let first = tokens.next().expect("peeked Kotlin bang");
            if tokens
                .peek()
                .is_some_and(|next| next.text == "!" && !next.space_before)
            {
                tokens.next();
                token.text.push_str("!!");
                result.push(token);
            } else {
                result.push(token);
                result.push(first);
            }
            continue;
        }
        if token.text == "?"
            && tokens
                .peek()
                .is_some_and(|next| next.text == ":" && !next.space_before)
        {
            token.text = "?:".to_owned();
            tokens.next();
        }
        result.push(token);
    }
    result
}

fn clear_kotlin_range_members(tokens: &mut [Token]) {
    let mut previous: Option<usize> = None;
    let mut before_previous: Option<usize> = None;
    for index in 0..tokens.len() {
        let significant = tokens[index].is_code()
            && !tokens[index].is_whitespace()
            && !tokens[index].text.trim().is_empty();
        if !significant {
            continue;
        }
        if tokens[index].member_name
            && previous.is_some_and(|previous| tokens[previous].text == ".")
            && before_previous.is_some_and(|previous| tokens[previous].text == ".")
        {
            tokens[index].member_name = false;
        }
        before_previous = previous;
        previous = Some(index);
    }
}

fn kotlin_numeric_parts(text: &str) -> Option<Vec<String>> {
    let bytes = text.as_bytes();
    let numeric_start = bytes.first().is_some_and(u8::is_ascii_digit)
        || (bytes.first() == Some(&b'.') && bytes.get(1).is_some_and(u8::is_ascii_digit));
    if !numeric_start || !text.contains('.') {
        return None;
    }
    let mut parts = Vec::new();
    let mut start = 0;
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'.' {
            index += 1;
            continue;
        }
        if start < index {
            parts.push(text[start..index].to_owned());
        }
        let dot_start = index;
        while index < bytes.len() && bytes[index] == b'.' {
            index += 1;
        }
        let mut remaining = index - dot_start;
        while remaining >= 3 {
            parts.push("...".to_owned());
            remaining -= 3;
        }
        for _ in 0..remaining {
            parts.push(".".to_owned());
        }
        start = index;
    }
    if start < text.len() {
        parts.push(text[start..].to_owned());
    }
    (parts.len() > 1).then_some(parts)
}

fn nesting_depth(
    tokens: &[SourceToken],
    languages: &[String],
    modified: bool,
    modified_before_nd: bool,
) -> i64 {
    if languages.iter().any(|name| name == "kotlin") {
        return kotlin_nesting_depth(tokens, modified, modified_before_nd);
    }
    if languages
        .iter()
        .any(|name| matches!(name.as_str(), "python" | "GDScript"))
    {
        return indentation_depth(tokens, modified, modified_before_nd);
    }
    let profile = NestingProfile::for_languages(languages);
    let javascript = languages.iter().any(|name| {
        matches!(
            name.as_str(),
            "javascript" | "js" | "typescript" | "ts" | "jsx" | "tsx"
        )
    });
    let mut machine = NdMachine {
        profile,
        ..Default::default()
    };
    for (index, token) in tokens.iter().enumerate() {
        if javascript
            && (js_line_end(tokens, index) || (machine.do_tail && js_do_tail_end(tokens, index)))
        {
            end_nd_statement(&mut machine.depth, &mut machine.awaiting);
        }
        if javascript && is_function_declaration_start(tokens, index) && machine.conditions == 0 {
            end_nd_statement(&mut machine.depth, &mut machine.awaiting);
        }
        if javascript && token.text == ";" && !is_for_header_semicolon(tokens, index) {
            machine.conditions = 0;
        }
        let count_condition = !javascript || !is_declaration_parameter_open(tokens, index);
        machine.process(token, count_condition);
    }
    machine.maximum
}

pub(crate) fn js_line_end(tokens: &[SourceToken], index: usize) -> bool {
    js_line_end_impl(tokens, index, false)
}

pub(crate) fn js_do_tail_end(tokens: &[SourceToken], index: usize) -> bool {
    js_line_end_impl(tokens, index, true)
}

fn js_line_end_impl(tokens: &[SourceToken], index: usize, allow_closer: bool) -> bool {
    if index == 0 || tokens[index].line == tokens[index - 1].line {
        return false;
    }
    let current = tokens[index].text.as_str();
    let starts_statement = current.chars().next().is_some_and(|first| {
        if first.is_alphanumeric() || matches!(first, '_' | '$' | '#' | '\'' | '"') {
            !matches!(current, "in" | "instanceof")
        } else {
            matches!(
                current,
                "++" | "--" | "!" | "~" | "{" | "@" | "}" | ")" | "]"
            )
        }
    });
    if (!allow_closer && matches!(current, ";" | "}" | ")" | "]")) || !starts_statement {
        return false;
    }
    let previous_index = index - 1;
    let previous = tokens[previous_index].text.as_str();
    if matches!(previous, ")" | "]") {
        return allow_closer;
    }
    if matches!(previous, "const" | "void") {
        return previous_index > 0
            && matches!(tokens[previous_index - 1].text.as_str(), "as" | "satisfies");
    }
    if matches!(previous, "!" | "++" | "--") {
        return js_postfix_at(tokens, previous_index);
    }
    if matches!(
        previous,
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
    ) {
        return previous_index > 0
            && matches!(tokens[previous_index - 1].text.as_str(), "." | "?.");
    }
    js_value_end(previous)
}

fn is_for_header_semicolon(tokens: &[SourceToken], index: usize) -> bool {
    let mut closed = 0_usize;
    let mut cursor = index;
    while cursor > 0 {
        cursor -= 1;
        match tokens[cursor].text.as_str() {
            ")" | "]" => closed += 1,
            "(" | "[" => {
                if closed > 0 {
                    closed -= 1;
                } else {
                    return cursor > 0 && tokens[cursor - 1].text == "for";
                }
            }
            _ => {}
        }
    }
    false
}

fn is_function_declaration_start(tokens: &[SourceToken], index: usize) -> bool {
    if tokens[index].text != "function" || tokens[index].member_name {
        return false;
    }
    index == 0
        || matches!(
            tokens[index - 1].text.as_str(),
            "{" | "}" | ";" | ")" | "else" | "do" | "try" | "finally" | "catch"
        )
}

fn is_declaration_parameter_open(tokens: &[SourceToken], index: usize) -> bool {
    if tokens[index].text != "(" || index == 0 {
        return false;
    }
    let previous = index - 1;
    if tokens[previous].member_name {
        return false;
    }
    let previous_text = tokens[previous].text.as_str();
    if previous_text == "function" {
        return true;
    }
    if previous > 0 && tokens[previous - 1].text == "function" && !tokens[previous - 1].member_name
    {
        return true;
    }
    previous_text == "="
        && previous > 0
        && is_identifier(tokens[previous - 1].text.as_str())
        && tokens.get(index + 1).is_some_and(|next| next.text == ";")
}

fn js_value_end(text: &str) -> bool {
    text.chars().next().is_some_and(|first| {
        first.is_alphanumeric() || matches!(first, '_' | '$' | '#' | '\'' | '"' | '`')
    }) && !matches!(
        text,
        "var"
            | "let"
            | "const"
            | "case"
            | "function"
            | "class"
            | "extends"
            | "throw"
            | "if"
            | "for"
            | "while"
            | "switch"
            | "catch"
            | "with"
            | "else"
            | "do"
            | "try"
            | "finally"
    )
}

fn js_postfix_at(tokens: &[SourceToken], operator: usize) -> bool {
    let mut cursor = operator;
    while tokens[cursor].text == "!" {
        if cursor == 0 {
            return false;
        }
        cursor -= 1;
        if tokens[cursor].text != "!" {
            return js_value_before(tokens, cursor);
        }
    }
    cursor > 0 && js_value_before(tokens, cursor - 1)
}

fn js_value_before(tokens: &[SourceToken], index: usize) -> bool {
    let text = tokens[index].text.as_str();
    if matches!(text, ")" | "]" | "}") {
        return true;
    }
    if matches!(
        text,
        "return"
            | "throw"
            | "yield"
            | "await"
            | "new"
            | "delete"
            | "void"
            | "typeof"
            | "in"
            | "instanceof"
            | "of"
            | "as"
            | "satisfies"
            | "keyof"
            | "var"
            | "let"
            | "const"
            | "case"
            | "function"
            | "class"
            | "extends"
    ) {
        return index > 0 && matches!(tokens[index - 1].text.as_str(), "." | "?.");
    }
    js_value_end(text)
}

fn kotlin_nesting_depth(tokens: &[SourceToken], modified: bool, modified_before_nd: bool) -> i64 {
    let mut machine = KotlinNdMachine::default();
    let mut previous_line = None;
    for token in tokens {
        let newline = previous_line != Some(token.line) || token.text.contains('\n');
        if modified && modified_before_nd {
            apply_modified_nd(token, &mut machine.depth, &mut machine.maximum);
        }
        machine.process(token, newline);
        if modified && !modified_before_nd {
            apply_modified_nd(token, &mut machine.depth, &mut machine.maximum);
        }
        previous_line = Some(token.line);
    }
    machine.maximum
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum KHeader {
    If,
    While,
    Do,
    Branch,
    Other,
}

#[derive(Clone, Copy)]
enum KBlock {
    Levels(i64),
    Expression {
        enclosing: i64,
        header: Option<KHeader>,
    },
    Argument,
}

#[derive(Default)]
struct KotlinNdMachine<'a> {
    depth: i64,
    maximum: i64,
    awaiting: i64,
    blocks: Vec<KBlock>,
    previous_else: bool,
    previous: Option<&'a str>,
    matched_if: bool,
    needs_operand: bool,
}

impl<'a> KotlinNdMachine<'a> {
    fn process(&mut self, token: &'a SourceToken, newline: bool) {
        let text = token.text.as_str();
        let body_token = matches!(
            text,
            "else" | "do" | "while" | "(" | ")" | "[" | "]" | "}" | ";" | ","
        );
        if !body_token && !matches!(self.previous, Some("else" | "do")) && !newline {
            self.needs_operand = self.previous.is_some_and(|previous| {
                !matches!(
                    previous,
                    "." | "::" | "(" | "[" | "{" | "," | ":" | "=" | "->"
                ) && is_identifier(text)
                    && !self.needs_operand
                    && is_infix_receiver(self.previous)
            });
            self.previous = Some(text);
            self.process_generic(token);
            return;
        }

        if self.previous == Some("else") && text != "if" {
            self.previous_else = false;
            if self.matched_if {
                self.close_level();
            }
        }
        if text == "else" {
            self.matched_if = self.close_expression(Some(KHeader::Branch)).is_some();
        } else if self.maximum > 0
            && self.has_pending_body(KHeader::Branch)
            && self.ends_body(self.previous, text, newline, self.needs_operand)
        {
            while self.close_expression(Some(KHeader::Branch)).is_some() {}
            end_nd_statement(&mut self.depth, &mut self.awaiting);
        }
        if self.previous == Some("do") && text != "while" {
            open_level(&mut self.depth, &mut self.awaiting, &mut self.maximum);
        }

        if matches!(text, "(" | "[") {
            let header = match self.previous {
                Some("if") => Some(KHeader::If),
                Some("while") => Some(KHeader::While),
                Some("for" | "catch") => Some(KHeader::Other),
                _ => None,
            };
            self.open_expression(header);
            self.needs_operand = false;
        } else if matches!(text, ")" | "]") {
            let header = self.close_expression(None);
            self.needs_operand = header.is_some();
            if header == Some(KHeader::If) {
                self.open_expression(Some(KHeader::Branch));
            } else if header == Some(KHeader::While)
                && self.close_expression(Some(KHeader::Do)).is_some()
            {
                self.needs_operand = false;
            }
        } else {
            if text == "do" {
                self.open_expression(Some(KHeader::Do));
            }
            self.needs_operand = is_identifier(text)
                && !self.needs_operand
                && !newline
                && is_infix_receiver(self.previous);
        }
        self.previous = Some(text);
        self.process_generic(token);
    }

    fn ends_body(
        &self,
        previous: Option<&str>,
        text: &str,
        newline: bool,
        needs_operand: bool,
    ) -> bool {
        if matches!(text, "}" | ")" | "]" | ";") || (previous == Some("else") && text == "->") {
            return true;
        }
        if text == "," {
            return self.in_argument_group();
        }
        (newline || text == "while") && !needs_operand && starts_statement(previous, text)
    }

    fn process_generic(&mut self, token: &SourceToken) {
        let text = token.text.as_str();
        match text {
            "}" => self.close_block(),
            "{" => self.open_block(),
            ";" => {
                self.previous_else = false;
                end_nd_statement(&mut self.depth, &mut self.awaiting);
            }
            "else" if !token.member_name => self.previous_else = true,
            "if" | "for" | "while" | "catch" | "case" | "try" | "def"
                if !token.member_name && !token.optional =>
            {
                if text == "if" && self.previous_else {
                    self.previous_else = false;
                } else {
                    open_level(&mut self.depth, &mut self.awaiting, &mut self.maximum);
                    self.previous_else = false;
                }
            }
            _ => {}
        }
    }

    fn close_level(&mut self) {
        if self.awaiting > 0 {
            self.awaiting -= 1;
            self.depth -= 1;
        }
    }

    fn open_expression(&mut self, header: Option<KHeader>) {
        if header.is_none() && self.awaiting == 0 {
            self.blocks.push(KBlock::Argument);
            return;
        }
        let enclosing = self.awaiting;
        self.blocks.push(KBlock::Expression { enclosing, header });
        self.awaiting = 0;
    }

    fn close_expression(&mut self, header: Option<KHeader>) -> Option<KHeader> {
        match self.blocks.last().copied() {
            Some(KBlock::Argument) => {
                if header.is_none() {
                    self.blocks.pop();
                }
                None
            }
            Some(KBlock::Expression {
                header: current, ..
            }) if header.is_none() || header == current => {
                self.close_block();
                current
            }
            _ => None,
        }
    }

    fn has_pending_body(&self, header: KHeader) -> bool {
        self.awaiting > 0
            || matches!(
                self.blocks.last(),
                Some(KBlock::Expression {
                    header: Some(current),
                    ..
                }) if *current == header
            )
    }

    fn in_argument_group(&self) -> bool {
        matches!(
            self.blocks.last(),
            Some(KBlock::Argument) | Some(KBlock::Expression { header: None, .. })
        )
    }

    fn open_block(&mut self) {
        self.blocks.push(KBlock::Levels(self.awaiting));
        self.awaiting = 0;
    }

    fn close_block(&mut self) {
        match self.blocks.pop().unwrap_or(KBlock::Levels(1)) {
            KBlock::Levels(released) => self.depth -= released,
            KBlock::Expression { enclosing, .. } => {
                let released = self.awaiting;
                self.awaiting = enclosing;
                self.depth -= released;
            }
            KBlock::Argument => {
                let released = self.awaiting;
                self.awaiting = 0;
                self.depth -= released;
            }
        }
        if self.depth < 0 {
            self.depth = 0;
            self.awaiting = 0;
            self.blocks.clear();
            self.previous_else = false;
        }
    }
}

fn is_identifier(text: &str) -> bool {
    let mut characters = text.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    (first.is_alphabetic() || first == '_')
        && characters.all(|character| character.is_alphanumeric() || character == '_')
}

fn is_infix_receiver(token: Option<&str>) -> bool {
    token.is_some_and(|token| {
        !matches!(
            token,
            "return" | "throw" | "else" | "do" | "in" | "is" | "as"
        ) && (is_identifier(token)
            || matches!(token, ")" | "]" | "}")
            || token
                .chars()
                .next()
                .is_some_and(|character| matches!(character, '"' | '\'' | '`' | '0'..='9')))
    })
}

fn starts_statement(previous: Option<&str>, token: &str) -> bool {
    previous.is_none_or(|previous| {
        !matches!(
            previous,
            "if" | "while"
                | "for"
                | "catch"
                | "else"
                | "="
                | "+="
                | "-="
                | "."
                | "?:"
                | "&&"
                | "||"
                | "+"
                | "-"
                | "*"
                | "/"
                | "%"
                | "=="
                | "!="
                | "==="
                | "!=="
                | "<"
                | ">"
                | "<="
                | ">="
                | "in"
                | "is"
                | "as"
                | "as?"
                | "->"
                | "throw"
                | ","
                | ":"
                | "@"
        )
    }) && !matches!(
        token,
        "," | "." | "?" | "?:" | "&&" | "||" | "as" | "as?" | "catch" | "finally"
    )
}

enum NDBlock {
    Levels(i64),
    Expression(i64),
}

struct DoBody {
    scope: usize,
    depth: i64,
    awaiting: i64,
}

fn close_do_body(
    blocks: &mut Vec<NDBlock>,
    do_bodies: &mut Vec<DoBody>,
    depth: &mut i64,
    awaiting: &mut i64,
    previous_text: Option<&str>,
) -> bool {
    let Some(body) = do_bodies.last() else {
        return false;
    };
    if !matches!(previous_text, Some(";" | "}")) || blocks.len() != body.scope {
        return false;
    }
    let body = do_bodies.pop().expect("do body checked above");
    blocks.truncate(body.scope);
    *depth = body.depth;
    *awaiting = body.awaiting;
    true
}

struct NestingProfile {
    loops: &'static [&'static str],
    block_starts: &'static [&'static str],
    block_ends: &'static [&'static str],
    else_if_prefixes: &'static [&'static str],
    else_if_word: &'static str,
    question: bool,
    has_do_while: bool,
}

const DEFAULT_NESTING_PROFILE: NestingProfile = NestingProfile {
    loops: &[
        "if", "for", "foreach", "while", "catch", "case", "try", "def",
    ],
    block_starts: &["{"],
    block_ends: &["}"],
    else_if_prefixes: &[],
    else_if_word: "",
    question: true,
    has_do_while: false,
};

const C_LIKE_NESTING_PROFILE: NestingProfile = NestingProfile {
    has_do_while: true,
    ..DEFAULT_NESTING_PROFILE
};

const PHP_NESTING_PROFILE: NestingProfile = NestingProfile {
    else_if_prefixes: &["}", ";", ":"],
    else_if_word: "elseif",
    has_do_while: true,
    ..DEFAULT_NESTING_PROFILE
};

const PERL_NESTING_PROFILE: NestingProfile = NestingProfile {
    else_if_prefixes: &["}"],
    else_if_word: "elsif",
    ..DEFAULT_NESTING_PROFILE
};

const ST_NESTING_PROFILE: NestingProfile = NestingProfile {
    loops: &[
        "if", "case", "for", "while", "repeat", "IF", "CASE", "FOR", "WHILE", "REPEAT", "elsif",
        "ELSIF",
    ],
    block_starts: &["then", "do", "of", "repeat", "THEN", "DO", "OF", "REPEAT"],
    block_ends: &["END", "elsif", "ELSIF"],
    question: false,
    ..DEFAULT_NESTING_PROFILE
};

impl Default for NestingProfile {
    fn default() -> Self {
        DEFAULT_NESTING_PROFILE
    }
}

impl NestingProfile {
    fn for_languages(languages: &[String]) -> Self {
        if languages.iter().any(|name| name == "php") {
            PHP_NESTING_PROFILE
        } else if languages.iter().any(|name| name == "perl") {
            PERL_NESTING_PROFILE
        } else if languages.iter().any(|name| name == "st") {
            ST_NESTING_PROFILE
        } else if languages.iter().any(|name| name == "twig") {
            Self {
                loops: &["if", "for", "?"],
                question: false,
                ..DEFAULT_NESTING_PROFILE
            }
        } else if languages.iter().any(|name| {
            matches!(
                name.as_str(),
                "cpp"
                    | "c"
                    | "csharp"
                    | "dart"
                    | "java"
                    | "javascript"
                    | "js"
                    | "typescript"
                    | "ts"
                    | "jsx"
                    | "tsx"
                    | "solidity"
                    | "objc"
                    | "objective-c"
            )
        }) {
            C_LIKE_NESTING_PROFILE
        } else {
            DEFAULT_NESTING_PROFILE
        }
    }

    fn is_loop(&self, text: &str) -> bool {
        self.loops.contains(&text) || (self.question && text == "?")
    }

    fn is_else_if(&self, text: Option<&str>) -> bool {
        !self.else_if_word.is_empty()
            && text.is_some_and(|text| text.eq_ignore_ascii_case(self.else_if_word))
    }

    fn is_block_start(&self, text: &str) -> bool {
        self.block_starts.contains(&text)
    }

    fn is_block_end(&self, text: &str) -> bool {
        self.block_ends.contains(&text)
    }
}

fn end_nd_statement(depth: &mut i64, awaiting: &mut i64) {
    let levels = *awaiting;
    if levels != 0 {
        *awaiting = 0;
        *depth -= levels;
    }
}

fn open_level(depth: &mut i64, awaiting: &mut i64, maximum: &mut i64) {
    *awaiting += 1;
    *depth += 1;
    *maximum = (*maximum).max(*depth);
}

#[derive(Default)]
struct NdMachine<'a> {
    profile: NestingProfile,
    depth: i64,
    maximum: i64,
    awaiting: i64,
    blocks: Vec<NDBlock>,
    do_bodies: Vec<DoBody>,
    conditions: i64,
    previous_else: bool,
    previous_text: Option<&'a str>,
    before_word: Option<&'a str>,
    previous_line: Option<i64>,
    do_tail: bool,
}

impl<'a> NdMachine<'a> {
    fn process(&mut self, token: &'a SourceToken, count_condition: bool) {
        let text = token.text.as_str();
        let line_changed = self.previous_line != Some(token.line);
        if line_changed {
            self.do_tail = false;
        }
        self.update_conditions(text, count_condition);
        let expression_brace = self.expression_brace(text);
        self.start_do_body(text, token.member_name);
        let closed_do = self.finish_do_body(text);
        self.close_block(text);
        self.open_loop(token);
        self.open_block(text, expression_brace);
        if closed_do {
            self.do_tail = true;
        }
        self.remember(text);
        self.previous_line = Some(token.line);
    }

    fn update_conditions(&mut self, text: &str, count_condition: bool) {
        match text {
            "(" => {
                if count_condition {
                    self.conditions += 1;
                    if self.profile.is_else_if(self.previous_text)
                        && self
                            .before_word
                            .is_some_and(|word| self.profile.else_if_prefixes.contains(&word))
                        && self.awaiting == 0
                    {
                        open_level(&mut self.depth, &mut self.awaiting, &mut self.maximum);
                    }
                }
            }
            ")" => self.conditions = (self.conditions - 1).max(0),
            _ => {}
        }
    }

    fn expression_brace(&self, text: &str) -> bool {
        text == "${"
            || (text == "{"
                && self.conditions > 0
                && matches!(self.previous_text, Some("&&" | "||" | "and" | "or" | "??")))
    }

    fn start_do_body(&mut self, text: &str, member_name: bool) {
        if text == "do" && self.profile.has_do_while && !member_name {
            self.do_bodies.push(DoBody {
                scope: self.blocks.len(),
                depth: self.depth,
                awaiting: self.awaiting,
            });
        }
    }

    fn finish_do_body(&mut self, text: &str) -> bool {
        if text == "while" && self.profile.has_do_while {
            return close_do_body(
                &mut self.blocks,
                &mut self.do_bodies,
                &mut self.depth,
                &mut self.awaiting,
                self.previous_text,
            );
        }
        false
    }

    fn close_block(&mut self, text: &str) {
        if !self.profile.is_block_end(text) {
            return;
        }
        match self.blocks.pop().unwrap_or(NDBlock::Levels(1)) {
            NDBlock::Levels(released) => self.depth -= released,
            NDBlock::Expression(enclosing) => {
                self.depth -= self.awaiting;
                self.awaiting = enclosing;
            }
        }
        if self.depth < 0 {
            self.depth = 0;
            self.awaiting = 0;
            self.blocks.clear();
            self.do_bodies.clear();
        }
        self.previous_else = false;
    }

    fn open_loop(&mut self, token: &SourceToken) {
        let text = token.text.as_str();
        if self.profile.is_loop(text) && !token.member_name && !token.optional {
            if text != "if" || !self.previous_else {
                open_level(&mut self.depth, &mut self.awaiting, &mut self.maximum);
            }
            self.previous_else = false;
        } else if text == "else" && !token.member_name {
            self.previous_else = true;
        }
    }

    fn open_block(&mut self, text: &str, expression_brace: bool) {
        if expression_brace {
            self.blocks.push(NDBlock::Expression(self.awaiting));
            self.awaiting = 0;
        } else if self.profile.is_block_start(text) {
            self.blocks.push(NDBlock::Levels(self.awaiting));
            self.awaiting = 0;
        } else if text == ";" && self.conditions == 0 {
            end_nd_statement(&mut self.depth, &mut self.awaiting);
            self.previous_else = false;
        }
    }

    fn remember(&mut self, text: &'a str) {
        if !text.trim().is_empty() && text != "\n" && text != "\r" {
            self.before_word = self.previous_text;
            self.previous_text = Some(text);
        }
    }
}

fn is_loop(text: &str) -> bool {
    DEFAULT_NESTING_PROFILE.is_loop(text)
}

fn indentation_depth(tokens: &[SourceToken], modified: bool, modified_before_nd: bool) -> i64 {
    let mut maximum = 0_i64;
    let mut depth = 0_i64;
    let mut previous_else = false;
    for token in tokens {
        let text = token.text.as_str();
        if modified && modified_before_nd {
            apply_modified_nd(token, &mut depth, &mut maximum);
        }
        if text == "else" && !token.member_name {
            previous_else = true;
        }
        if is_loop(text) && !token.member_name && !token.optional {
            if text != "if" || !previous_else {
                depth += 1;
                maximum = maximum.max(depth);
            }
            previous_else = false;
        }
        if modified && !modified_before_nd {
            apply_modified_nd(token, &mut depth, &mut maximum);
        }
        if text == ";" {
            previous_else = false;
        }
    }
    maximum
}

fn apply_modified_nd(token: &SourceToken, depth: &mut i64, maximum: &mut i64) {
    match token.soft_keyword {
        SoftKeyword::Match => {
            *depth += 1;
            *maximum = (*maximum).max(*depth);
        }
        SoftKeyword::Case => {
            *depth = (*depth - 1).max(0);
        }
        SoftKeyword::None => {}
    }
}
