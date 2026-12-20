use crate::domain::context::AnalysisContext;
use crate::domain::lang::ReaderSpec;
use crate::lex::{Token, TokenKind, match_wildcard_type_arguments};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["cs"],
    language_names: &["csharp"],
    conditions: &["if", "for", "while", "catch", "&&", "||", "??", "case", "?"],
    tokenize: tokenize_csharp,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

const CSHARP_KEYWORDS: &[&str] = &[
    "abstract",
    "as",
    "base",
    "bool",
    "break",
    "byte",
    "case",
    "catch",
    "char",
    "checked",
    "class",
    "const",
    "continue",
    "decimal",
    "default",
    "delegate",
    "do",
    "double",
    "else",
    "enum",
    "event",
    "explicit",
    "extern",
    "false",
    "finally",
    "fixed",
    "float",
    "for",
    "foreach",
    "goto",
    "if",
    "implicit",
    "in",
    "int",
    "interface",
    "internal",
    "is",
    "lock",
    "long",
    "namespace",
    "new",
    "null",
    "object",
    "operator",
    "out",
    "override",
    "params",
    "private",
    "protected",
    "public",
    "readonly",
    "record",
    "ref",
    "return",
    "sbyte",
    "sealed",
    "short",
    "sizeof",
    "stackalloc",
    "static",
    "string",
    "struct",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "typeof",
    "uint",
    "ulong",
    "unchecked",
    "unsafe",
    "ushort",
    "using",
    "virtual",
    "void",
    "volatile",
    "while",
];

fn is_csharp_keyword(word: &str) -> bool {
    CSHARP_KEYWORDS.binary_search(&word).is_ok()
}

fn strip_verbatim_name(token: &str) -> &str {
    if let Some(rest) = token.strip_prefix('@')
        && rest
            .chars()
            .next()
            .is_some_and(|c| c.is_alphabetic() || c == '_')
    {
        return rest;
    }
    token
}

fn is_ident_start(ch: char) -> bool {
    ch.is_alphabetic() || ch == '_'
}

fn is_ident_continue(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn is_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(is_ident_start) && chars.all(is_ident_continue)
}

pub fn tokenize_csharp(source: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        let rest = &source[i..];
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
            tokens.push(Token::with_kind(&source[start..i], TokenKind::Whitespace));
            continue;
        }

        // Line comment // (C# // does NOT line-continue with \)
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            let start = i;
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            tokens.push(Token::with_kind(&source[start..i], TokenKind::Comment));
            continue;
        }

        // Block comment /* ... */
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = if i + 1 < len { i + 2 } else { len };
            tokens.push(Token::with_kind(&source[start..i], TokenKind::Comment));
            continue;
        }

        // Preprocessor directive #... (with backslash continuation)
        if b == b'#' {
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len && bytes[i + 1] == b'\n' {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'\\'
                    && i + 2 < len
                    && bytes[i + 1] == b'\r'
                    && bytes[i + 2] == b'\n'
                {
                    i += 3;
                    continue;
                }
                if bytes[i] == b'\n' {
                    break;
                }
                i += 1;
            }
            tokens.push(Token::with_kind(&source[start..i], TokenKind::Preprocessor));
            continue;
        }

        // Verbatim string literal @"..." (escaped with "")
        if b == b'@' && i + 1 < len && bytes[i + 1] == b'"' {
            let start = i;
            i += 2;
            while i < len {
                if bytes[i] == b'"' {
                    if i + 1 < len && bytes[i + 1] == b'"' {
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
            tokens.push(Token::new(&source[start..i]));
            continue;
        }

        // Verbatim keyword @if, @class, etc. (keeps @keyword whole; splits @T)
        if b == b'@' {
            let word_start = i + 1;
            let mut j = word_start;
            while j < len {
                if let Some(ch) = source[j..].chars().next()
                    && is_ident_continue(ch)
                {
                    j += ch.len_utf8();
                    continue;
                }
                break;
            }
            if j > word_start && is_csharp_keyword(&source[word_start..j]) {
                tokens.push(Token::new(&source[i..j]));
                i = j;
                continue;
            }
            tokens.push(Token::new("@"));
            i += 1;
            continue;
        }

        // C# 11 raw string literal: """...""" (3+ quotes matching exact count)
        if b == b'"' && i + 2 < len && bytes[i + 1] == b'"' && bytes[i + 2] == b'"' {
            let start = i;
            let mut qcount = 0;
            while i + qcount < len && bytes[i + qcount] == b'"' {
                qcount += 1;
            }
            let mut j = i + qcount;
            let mut found = None;
            while j + qcount <= len {
                if bytes[j] == b'"' {
                    let mut run = 0;
                    while j + run < len && bytes[j + run] == b'"' {
                        run += 1;
                    }
                    if run >= qcount {
                        // Python regex `(?P<q>"{3,})(?!").*?(?P=q)(?!")` matches the last qcount quotes of a run if run >= qcount
                        found = Some(j + run);
                        break;
                    }
                    j += run;
                } else {
                    j += 1;
                }
            }
            if let Some(end) = found {
                tokens.push(Token::new(&source[start..end]));
                i = end;
                continue;
            }
        }

        // Regular double/single quoted string or char literal
        if b == b'"' || b == b'\'' {
            let quote = b;
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                if bytes[i] == b'\n' {
                    break;
                }
                i += 1;
            }
            tokens.push(Token::new(&source[start..i]));
            continue;
        }

        // Wildcard / nullable generic type arguments <...>
        if b == b'<'
            && let Some(end) = match_wildcard_type_arguments(rest)
        {
            tokens.push(Token::new(&rest[..end]));
            i += end;
            continue;
        }

        // Numbers (including floats like .5, 1.5e-2, 0xFF)
        if b.is_ascii_digit() || (b == b'.' && i + 1 < len && bytes[i + 1].is_ascii_digit()) {
            let start = i;
            if b == b'.' {
                i += 1;
                while i < len && bytes[i].is_ascii_digit() {
                    i += 1;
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
                tokens.push(Token::new(&source[start..i]));
                continue;
            }
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            if i < len && bytes[i] == b'.' {
                let dot_pos = i;
                i += 1;
                while i < len && bytes[i].is_ascii_digit() {
                    i += 1;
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
                if i == dot_pos + 1
                    && i < len
                    && (bytes[i].is_ascii_alphabetic() || bytes[i] == b'_')
                {
                    i = dot_pos;
                }
            }
            tokens.push(Token::new(&source[start..i]));
            continue;
        }

        // Identifiers
        if let Some(ch) = rest.chars().next()
            && is_ident_start(ch)
        {
            let start = i;
            i += ch.len_utf8();
            while i < len {
                if let Some(next_ch) = source[i..].chars().next()
                    && is_ident_continue(next_ch)
                {
                    i += next_ch.len_utf8();
                    continue;
                }
                break;
            }
            tokens.push(Token::new(&source[start..i]));
            continue;
        }

        // Multi-char operators matching token_pattern.py + ??
        let multi = [
            "===", "!==", ">>>", "...", "&&", "||", "??", "==", "!=", "<=", ">=", "=>", "->", "::",
            "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "++", "--", ".*", "->*",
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

// =========================================================================
// _CSharpNestingStackStates (explicit state machine)
// =========================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
enum NestingState {
    Global,
    Dot,
    ReadNamespace,
    ReadAttribute { depth: usize },
    ReadNamespaceName { saved: Vec<String> },
}

struct CSharpNesting {
    state: NestingState,
    last_token: Option<String>,
}

const NAMESPACE_SEPARATORS: &[&str] = &["<", ":", "final", "[", "extends", "implements"];

impl CSharpNesting {
    fn new() -> Self {
        Self {
            state: NestingState::Global,
            last_token: None,
        }
    }

    fn feed(&mut self, token: &str, context: &mut AnalysisContext) {
        self.step(token, context);
        self.last_token = Some(token.to_owned());
    }

    fn step(&mut self, token: &str, context: &mut AnalysisContext) {
        match &mut self.state {
            NestingState::Global => {
                if token == "." {
                    self.state = NestingState::Dot;
                } else if matches!(token, "struct" | "class" | "namespace" | "union") {
                    if matches!(token, "class" | "struct")
                        && self.last_token.as_deref() == Some(":")
                    {
                        return;
                    }
                    self.state = NestingState::ReadNamespace;
                } else if token == "{" {
                    context.add_bare_nesting();
                } else if token == "}" {
                    context.pop_nesting();
                }
            }
            NestingState::Dot => {
                self.state = NestingState::Global;
            }
            NestingState::ReadNamespace => {
                if token == "[" {
                    self.state = NestingState::ReadAttribute { depth: 1 };
                } else {
                    self.state = NestingState::ReadNamespaceName { saved: Vec::new() };
                    self.step(token, context);
                }
            }
            NestingState::ReadAttribute { depth } => {
                if token == "[" {
                    *depth += 1;
                } else if token == "]" {
                    *depth -= 1;
                    if *depth == 0 {
                        self.state = NestingState::ReadNamespace;
                    }
                }
            }
            NestingState::ReadNamespaceName { saved } => {
                if matches!(token, ")" | "(" | "{" | ";") {
                    let ns: String = saved
                        .iter()
                        .take_while(|t| !NAMESPACE_SEPARATORS.contains(&t.as_str()))
                        .map(String::as_str)
                        .collect();
                    self.state = NestingState::Global;
                    if token == "{" {
                        context.add_namespace(&ns);
                    }
                } else {
                    saved.push(token.to_owned());
                }
            }
        }
    }
}

// =========================================================================
// CSharpStates + _ExpressionBody (explicit state machine)
// =========================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
enum CSharpState {
    Global,
    ClassDecl,
    PrimaryCtor {
        depth: usize,
    },
    Function,
    TemplateInName {
        depth: usize,
    },
    Operator,
    OperatorNext,
    NameWithSpace,
    Dec {
        paren_depth: usize,
        bracket_stack: Vec<char>,
    },
    DecToImp,
    Constraints {
        tokens: Vec<String>,
    },
    Throw {
        depth: usize,
    },
    Throws,
    Noexcept,
    TrailingReturn,
    OldCParams {
        saved: Vec<String>,
    },
    InitList,
    OneInit,
    InitValParen {
        depth: usize,
    },
    InitValBrace {
        depth: usize,
    },
    Attribute {
        depth: usize,
    },
    Imp {
        depth: usize,
    },
    ExpressionBody,
}

struct ExpressionBody {
    method: bool,
    depth: usize,
    branches: Vec<Option<usize>>,
    pending_end: bool,
}

impl ExpressionBody {
    fn new() -> Self {
        Self {
            method: false,
            depth: 0,
            branches: Vec::new(),
            pending_end: false,
        }
    }

    fn restart_branch(&mut self, context: &mut AnalysisContext) {
        if let Some(Some(entry)) = self.branches.last().copied() {
            while self.depth > entry {
                context.pop_nesting();
                self.depth -= 1;
            }
            while self.depth < entry {
                context.add_bare_nesting();
                self.depth += 1;
            }
        }
        self.pending_end = false;
    }
}

struct CSharpMachine {
    state: CSharpState,
    in_primary_constructor: bool,
    class_name: Option<String>,
    enclosing_classes: Vec<(Option<String>, usize)>,
    open_braces: usize,
    expression: ExpressionBody,
}

impl CSharpMachine {
    fn new() -> Self {
        Self {
            state: CSharpState::Global,
            in_primary_constructor: false,
            class_name: None,
            enclosing_classes: Vec::new(),
            open_braces: 0,
            expression: ExpressionBody::new(),
        }
    }

    fn try_new_function(&mut self, name: &str, context: &mut AnalysisContext) {
        if self.in_primary_constructor {
            return;
        }
        context.try_new_function(name);
        self.state = if name == "operator" {
            CSharpState::Operator
        } else {
            CSharpState::Function
        };
        if let Some(class_name) = &self.class_name {
            context.current_function.name = format!("{class_name}::{name}");
        }
    }

    fn start_expression_body(&mut self, method: bool, context: &mut AnalysisContext) {
        if method {
            context.confirm_new_function();
            context.add_bare_nesting();
        }
        self.expression.method = method;
        self.state = CSharpState::ExpressionBody;
    }

    fn end_expression(&mut self, token: Option<&str>, context: &mut AnalysisContext) {
        if self.expression.method {
            context.pop_nesting();
        }
        self.expression.pending_end = false;
        for entry in &mut self.expression.branches {
            *entry = if *entry == Some(0) { Some(0) } else { None };
        }
        self.state = CSharpState::Global;
        if let Some(tok) = token {
            self.step(tok, context);
        }
    }

    fn step(&mut self, token: &str, context: &mut AnalysisContext) {
        let mut current = token.to_owned();
        let mut queue: Vec<String> = Vec::new();
        loop {
            let tok = current.as_str();
            let mut next_tok: Option<String> = None;
            let state = std::mem::replace(&mut self.state, CSharpState::Global);
            match state {
                CSharpState::Global => {
                    if tok == "=>" {
                        self.start_expression_body(false, context);
                    } else {
                        if tok == "{" {
                            self.open_braces += 1;
                        } else if tok == "}" {
                            let entered_at = self.enclosing_classes.last().map(|(_, d)| *d);
                            if entered_at == Some(self.open_braces) {
                                self.class_name = self.enclosing_classes.pop().unwrap().0;
                            } else if self.open_braces > 0 {
                                self.open_braces -= 1;
                            }
                        }
                        if matches!(tok, "class" | "struct" | "record") {
                            self.enclosing_classes
                                .push((self.class_name.clone(), self.open_braces));
                            self.class_name = None;
                            self.state = CSharpState::ClassDecl;
                        } else {
                            let name = strip_verbatim_name(tok);
                            if name
                                .chars()
                                .next()
                                .is_some_and(|c| c.is_alphabetic() || matches!(c, '_' | '~'))
                            {
                                self.try_new_function(name, context);
                            } else {
                                self.state = CSharpState::Global;
                            }
                        }
                    }
                }
                CSharpState::ClassDecl => {
                    if tok == "(" {
                        self.in_primary_constructor = true;
                        self.state = CSharpState::PrimaryCtor { depth: 1 };
                    } else if tok == "{" {
                        self.state = CSharpState::Global;
                    } else {
                        let name = strip_verbatim_name(tok);
                        if name.chars().next().is_some_and(|c| c.is_alphabetic())
                            && self.class_name.is_none()
                        {
                            self.class_name = Some(name.to_owned());
                        }
                        self.state = CSharpState::ClassDecl;
                    }
                }
                CSharpState::PrimaryCtor { mut depth } => {
                    if tok == "(" {
                        depth += 1;
                    } else if tok == ")" {
                        depth -= 1;
                    }
                    if depth == 0 {
                        self.in_primary_constructor = false;
                        self.state = CSharpState::ClassDecl;
                    } else {
                        self.state = CSharpState::PrimaryCtor { depth };
                    }
                }
                CSharpState::Function => {
                    if tok == "(" {
                        self.state = CSharpState::Dec {
                            paren_depth: 0,
                            bracket_stack: Vec::new(),
                        };
                        next_tok = Some(tok.to_owned());
                    } else if tok == "::" {
                        context.add_to_function_name(tok);
                        self.state = CSharpState::NameWithSpace;
                    } else if tok == "<" {
                        self.state = CSharpState::TemplateInName { depth: 0 };
                        next_tok = Some(tok.to_owned());
                    } else {
                        self.state = CSharpState::Global;
                        next_tok = Some(tok.to_owned());
                    }
                }
                CSharpState::TemplateInName { mut depth } => {
                    if tok == "<" {
                        depth += 1;
                    } else if tok == ">" {
                        depth = depth.saturating_sub(1);
                    }
                    context.add_to_function_name(tok);
                    self.state = if depth == 0 {
                        CSharpState::Function
                    } else {
                        CSharpState::TemplateInName { depth }
                    };
                }
                CSharpState::Operator => {
                    context.add_to_function_name(&format!(" {tok}"));
                    self.state = if tok != "(" {
                        CSharpState::OperatorNext
                    } else {
                        CSharpState::Operator
                    };
                }
                CSharpState::OperatorNext => {
                    if tok == "(" {
                        self.state = CSharpState::Function;
                        next_tok = Some(tok.to_owned());
                    } else if matches!(tok, ";" | "{" | "}") {
                        self.state = CSharpState::Global;
                        next_tok = Some(tok.to_owned());
                    } else {
                        context.add_to_function_name(&format!(" {tok}"));
                        self.state = CSharpState::OperatorNext;
                    }
                }
                CSharpState::NameWithSpace => {
                    self.state = if tok == "operator" {
                        CSharpState::Operator
                    } else {
                        CSharpState::Function
                    };
                    context.add_to_function_name(tok);
                }
                CSharpState::Dec {
                    mut paren_depth,
                    mut bracket_stack,
                } => {
                    if tok == "(" {
                        paren_depth += 1;
                    } else if tok == ")" {
                        paren_depth = paren_depth.saturating_sub(1);
                    }
                    let mut aborted = false;
                    if matches!(tok, "(" | "<") {
                        bracket_stack.push(tok.chars().next().unwrap());
                        context.add_to_long_name(tok);
                    } else if matches!(tok, ")" | ">") {
                        if bracket_stack.pop().is_some() {
                            context.add_to_long_name(tok);
                        } else {
                            aborted = true;
                        }
                    } else if bracket_stack.len() == 1 {
                        if tok != "void" {
                            context.parameter(tok, None);
                        }
                    } else {
                        context.add_to_long_name(tok);
                    }
                    if aborted {
                        self.state = CSharpState::Global;
                    } else if paren_depth == 0 {
                        self.state = CSharpState::DecToImp;
                    } else {
                        self.state = CSharpState::Dec {
                            paren_depth,
                            bracket_stack,
                        };
                    }
                }
                CSharpState::DecToImp => {
                    if tok == "where" && context.current_function.name.contains('<') {
                        self.state = CSharpState::Constraints {
                            tokens: vec![tok.to_owned()],
                        };
                    } else if tok == "=>" {
                        self.start_expression_body(true, context);
                    } else {
                        self.dec_to_imp_base(tok, context, &mut next_tok);
                    }
                }
                CSharpState::Constraints { mut tokens } => {
                    tokens.push(tok.to_owned());
                    let has_at = tokens.get(1).is_some_and(|t| t == "@");
                    let size = tokens.len() - usize::from(has_at);
                    let not_constraint = (size == 2 && !is_identifier(strip_verbatim_name(tok)))
                        || (size == 3 && tok != ":")
                        || tok == "}";
                    if not_constraint {
                        self.dec_to_imp_base("where", context, &mut next_tok);
                        for prev in tokens.into_iter().skip(1).rev() {
                            queue.push(prev);
                        }
                    } else if size > 3 && matches!(tok, ";" | "{" | "=>") {
                        self.state = CSharpState::DecToImp;
                        next_tok = Some(tok.to_owned());
                    } else {
                        self.state = CSharpState::Constraints { tokens };
                    }
                }
                CSharpState::Throw { mut depth } => {
                    if tok == "(" {
                        depth += 1;
                    } else if tok == ")" {
                        depth = depth.saturating_sub(1);
                    }
                    self.state = if depth == 0 {
                        CSharpState::DecToImp
                    } else {
                        CSharpState::Throw { depth }
                    };
                }
                CSharpState::Throws | CSharpState::TrailingReturn => {
                    if matches!(tok, ";" | "{") {
                        self.state = CSharpState::DecToImp;
                        next_tok = Some(tok.to_owned());
                    } else {
                        self.state = state;
                    }
                }
                CSharpState::Noexcept => {
                    self.state = if tok == "(" {
                        CSharpState::Throw { depth: 0 }
                    } else {
                        CSharpState::DecToImp
                    };
                    next_tok = Some(tok.to_owned());
                }
                CSharpState::OldCParams { mut saved } => {
                    saved.push(tok.to_owned());
                    if saved.len() == 2 && matches!(tok, ";" | "=" | "{") {
                        self.state = CSharpState::DecToImp;
                        next_tok = Some(tok.to_owned());
                    } else if tok == ";" {
                        self.state = CSharpState::DecToImp;
                    } else if tok == "(" && saved.len() == 2 && saved[0] == "requires" {
                        self.state = CSharpState::Throw { depth: 0 };
                        next_tok = Some(tok.to_owned());
                    } else if matches!(tok, "{" | "(") {
                        self.state = CSharpState::Global;
                        for prev in saved.into_iter().rev() {
                            queue.push(prev);
                        }
                    } else {
                        self.state = CSharpState::OldCParams { saved };
                    }
                }
                CSharpState::InitList => {
                    if tok == "=>" {
                        self.state = CSharpState::DecToImp;
                        next_tok = Some(tok.to_owned());
                    } else if tok == "{" {
                        context.confirm_new_function();
                        self.state = CSharpState::Imp { depth: 1 };
                    } else {
                        self.state = CSharpState::OneInit;
                    }
                }
                CSharpState::OneInit => {
                    if tok == "(" {
                        self.state = CSharpState::InitValParen { depth: 1 };
                    } else if tok == "{" {
                        self.state = CSharpState::InitValBrace { depth: 1 };
                    } else {
                        self.state = CSharpState::OneInit;
                    }
                }
                CSharpState::InitValParen { mut depth } => {
                    if tok == "(" {
                        depth += 1;
                    } else if tok == ")" {
                        depth -= 1;
                    }
                    self.state = if depth == 0 {
                        CSharpState::InitList
                    } else {
                        CSharpState::InitValParen { depth }
                    };
                }
                CSharpState::InitValBrace { mut depth } => {
                    if tok == "{" {
                        depth += 1;
                    } else if tok == "}" {
                        depth -= 1;
                    }
                    self.state = if depth == 0 {
                        CSharpState::InitList
                    } else {
                        CSharpState::InitValBrace { depth }
                    };
                }
                CSharpState::Attribute { mut depth } => {
                    if tok == "[" {
                        depth += 1;
                    } else if tok == "]" {
                        depth = depth.saturating_sub(1);
                    }
                    self.state = if depth == 0 {
                        CSharpState::DecToImp
                    } else {
                        CSharpState::Attribute { depth }
                    };
                }
                CSharpState::Imp { mut depth } => {
                    if tok == "{" {
                        depth += 1;
                    } else if tok == "}" {
                        depth = depth.saturating_sub(1);
                    }
                    self.state = if depth == 0 {
                        CSharpState::Global
                    } else {
                        CSharpState::Imp { depth }
                    };
                }
                CSharpState::ExpressionBody => {
                    self.state = CSharpState::ExpressionBody;
                    if tok == "{" {
                        self.expression.depth += 1;
                    } else if tok == "}" && self.expression.depth > 0 {
                        self.expression.depth -= 1;
                    } else if tok == ";" && self.expression.depth == 0 {
                        if self
                            .expression
                            .branches
                            .iter()
                            .any(|b| matches!(b, Some(d) if *d > 0))
                        {
                            self.expression.pending_end = true;
                        } else {
                            self.end_expression(None, context);
                        }
                    } else if tok == "}" && !self.expression.method {
                        self.end_expression(Some(tok), context);
                    }
                }
            }

            if let Some(tok) = next_tok {
                current = tok;
            } else if let Some(tok) = queue.pop() {
                current = tok;
            } else {
                break;
            }
        }
    }

    fn dec_to_imp_base(
        &mut self,
        tok: &str,
        context: &mut AnalysisContext,
        next_tok: &mut Option<String>,
    ) {
        if matches!(tok, "const" | "&" | "&&") {
            context.add_to_long_name(&format!(" {tok}"));
            self.state = CSharpState::DecToImp;
        } else if tok == "throw" {
            self.state = CSharpState::Throw { depth: 0 };
        } else if tok == "throws" {
            self.state = CSharpState::Throws;
        } else if tok == "->" {
            self.state = CSharpState::TrailingReturn;
        } else if tok == "noexcept" {
            self.state = CSharpState::Noexcept;
        } else if tok == "(" {
            let long_name = context.current_function.long_name.clone();
            self.try_new_function(&long_name, context);
            *next_tok = Some(tok.to_owned());
        } else if tok == "{" {
            context.confirm_new_function();
            self.state = CSharpState::Imp { depth: 1 };
        } else if tok == ":" {
            self.state = CSharpState::InitList;
        } else if tok == "[" {
            self.state = CSharpState::Attribute { depth: 0 };
            *next_tok = Some(tok.to_owned());
        } else if !tok
            .chars()
            .next()
            .is_some_and(|c| c.is_alphabetic() || c == '_')
        {
            context.abandon_declaration();
            self.state = CSharpState::Global;
            *next_tok = Some(tok.to_owned());
        } else {
            self.state = CSharpState::OldCParams {
                saved: vec![tok.to_owned()],
            };
        }
    }
}

fn parse_macro(text: &str) -> Option<(&str, &str)> {
    let rest = text.strip_prefix('#')?.trim_start();
    let end = rest
        .find(|c: char| !c.is_alphanumeric() && c != '_')
        .unwrap_or(rest.len());
    if end == 0 {
        return None;
    }
    Some((&rest[..end], rest[end..].trim_start()))
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    context.discard_unclosed_function = true;
    let mut decls = CSharpMachine::new();
    let mut nesting = CSharpNesting::new();
    let mut tilde = false;
    let mut alternate = false;

    let mut i = 0;
    while i < tokens.len() {
        let token = &tokens[i];
        i += 1;

        // Preprocessor branch tracking + macro conditions/newlines
        if token.kind == TokenKind::Preprocessor {
            if let Some((directive, remainder)) = parse_macro(&token.text) {
                match directive {
                    "if" => {
                        if alternate {
                            decls.expression.restart_branch(context);
                            alternate = false;
                        }
                        decls.expression.branches.push(Some(decls.expression.depth));
                        context.add_condition(1);
                    }
                    "ifdef" => {
                        context.add_condition(1);
                    }
                    "else" | "elif" => {
                        if directive == "elif" {
                            context.add_condition(1);
                        }
                        if let Some(top) = decls.expression.branches.last() {
                            alternate = top.is_some();
                        }
                    }
                    "endif" => {
                        if !decls.expression.branches.is_empty() {
                            decls.expression.branches.pop();
                            alternate = false;
                            if decls.expression.pending_end
                                && !decls
                                    .expression
                                    .branches
                                    .iter()
                                    .any(|b| matches!(b, Some(d) if *d > 0))
                            {
                                decls.end_expression(None, context);
                            }
                        }
                    }
                    "include" => {
                        let inc_tok = Token::new("#include");
                        let arg_tok = Token::new(if remainder.is_empty() {
                            "\"\""
                        } else {
                            remainder
                        });
                        for synthetic in [inc_tok, arg_tok] {
                            if let Some(processed) = context.process_token_ref(&synthetic) {
                                let t = processed.text.as_str();
                                decls.step(t, context);
                                nesting.feed(t, context);
                            }
                        }
                    }
                    _ => {}
                }
                for _ in 0..remainder.matches('\n').count() {
                    let nl = Token::with_kind("\n", TokenKind::Newline);
                    let _ = context.process_token_ref(&nl);
                }
            }
            continue;
        }

        if token.is_newline() {
            let _ = context.process_token_ref(token);
            continue;
        }
        if token.is_whitespace() {
            continue;
        }
        if token.is_comment() {
            let _ = context.process_token_ref(token);
            continue;
        }

        if alternate || decls.expression.pending_end {
            if alternate {
                decls.expression.restart_branch(context);
                alternate = false;
            } else {
                decls.end_expression(None, context);
            }
        }

        if tilde {
            tilde = false;
            let combined = Token::new(format!("~{}", token.text));
            if let Some(processed) = context.process_token_ref(&combined) {
                let t = processed.text.as_str();
                decls.step(t, context);
                nesting.feed(t, context);
            }
            continue;
        }
        if token.text == "~" {
            tilde = true;
            continue;
        }

        let Some(processed) = context.process_token_ref(token) else {
            continue;
        };
        let t = processed.text.as_str();
        decls.step(t, context);
        nesting.feed(t, context);
    }

    Ok(())
}
