use crate::analysis::{AnalysisContext, Nesting};
use crate::model::FunctionInfo;
use crate::reader::ReaderSpec;
use crate::token::{match_wildcard_type_arguments, Token, TokenKind};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["java"],
    language_names: &["java"],
    conditions: &["if", "for", "while", "catch", "&&", "||", "case", "?"],
    tokenize: tokenize_java,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

const JAVA_CLASS_MODIFIERS: &[&str] = &[
    "abstract",
    "default",
    "final",
    "native",
    "non-sealed",
    "private",
    "protected",
    "public",
    "sealed",
    "static",
    "strictfp",
    "synchronized",
    "transient",
    "volatile",
];

const JAVA_TYPE_KEYWORDS: &[&str] = &[
    "boolean", "byte", "char", "double", "float", "int", "long", "short", "var", "void",
];

const JAVA_STATEMENT_KEYWORDS: &[&str] = &[
    "assert",
    "break",
    "catch",
    "continue",
    "do",
    "else",
    "finally",
    "for",
    "if",
    "instanceof",
    "return",
    "switch",
    "synchronized",
    "throw",
    "try",
    "while",
];

fn is_java_class_modifier(s: &str) -> bool {
    JAVA_CLASS_MODIFIERS.binary_search(&s).is_ok()
}

fn is_java_type_keyword(s: &str) -> bool {
    JAVA_TYPE_KEYWORDS.binary_search(&s).is_ok()
}

fn is_java_statement_keyword(s: &str) -> bool {
    JAVA_STATEMENT_KEYWORDS.binary_search(&s).is_ok()
}

fn is_ident_start(ch: char) -> bool {
    ch.is_alphabetic() || ch == '_'
}

fn is_ident_continue(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn java_record_begins_type_declaration(
    last_token: Option<&str>,
    after_unqualified_annotation: bool,
) -> bool {
    if after_unqualified_annotation {
        return true;
    }
    let Some(last) = last_token else {
        return true;
    };
    if is_java_type_keyword(last) {
        return false;
    }
    if matches!(last, "]" | ">") {
        return false;
    }
    let Some(first) = last.chars().next() else {
        return false;
    };
    if matches!(first, '_' | '{' | '$') {
        if last == "{" {
            return true;
        }
        return false;
    }
    if first.is_alphabetic() {
        if first.is_lowercase() && is_java_class_modifier(last) {
            return true;
        }
        if first.is_uppercase() {
            return false;
        }
    }
    matches!(last, "{" | "}" | ";" | ")" | "@")
}

// =========================================================================
// Java Tokenizer (text blocks """...""" + JLS 3.3 \uXXXX Unicode escapes)
// =========================================================================

fn match_java_text_block(rest: &str) -> Option<usize> {
    let bytes = rest.as_bytes();
    if bytes.len() < 4 || !rest.starts_with("\"\"\"") {
        return None;
    }
    let mut i = 3;
    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | 0x0c) {
        i += 1;
    }
    if i < bytes.len() && bytes[i] == b'\r' {
        i += 1;
        if i < bytes.len() && bytes[i] == b'\n' {
            i += 1;
        }
    } else if i < bytes.len() && bytes[i] == b'\n' {
        i += 1;
    } else {
        return None;
    }
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if bytes[i] == b'"'
            && i + 2 < bytes.len()
            && bytes[i + 1] == b'"'
            && bytes[i + 2] == b'"'
        {
            return Some(i + 3);
        }
        i += 1;
    }
    None
}

fn translate_unicode_view(source: &str) -> (String, Vec<usize>) {
    // Returns (translated_view, raw_offset_for_each_view_byte_plus_end)
    let mut view = String::with_capacity(source.len());
    let mut byte_map = Vec::with_capacity(source.len() + 1);
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut backslashes = 0_usize;
    let mut prev_escape = false;

    while i < len {
        if bytes[i] == b'\\' {
            let mut u_end = i + 1;
            while u_end < len && bytes[u_end] == b'u' {
                u_end += 1;
            }
            let eligible = prev_escape || backslashes % 2 == 0;
            if u_end > i + 1
                && u_end + 4 <= len
                && bytes[u_end..u_end + 4]
                    .iter()
                    .all(|b| b.is_ascii_hexdigit())
                && eligible
            {
                let hex = &source[u_end..u_end + 4];
                if let Ok(code) = u32::from_str_radix(hex, 16) {
                    if let Some(ch) = char::from_u32(code) {
                        let start = view.len();
                        view.push(ch);
                        for _ in start..view.len() {
                            byte_map.push(i);
                        }
                        prev_escape = true;
                        backslashes = if ch == '\\' { backslashes + 1 } else { 0 };
                        i = u_end + 4;
                        continue;
                    }
                }
            }
            view.push('\\');
            byte_map.push(i);
            prev_escape = false;
            backslashes += 1;
            i += 1;
            continue;
        }
        let ch = source[i..].chars().next().expect("valid char");
        let start = view.len();
        view.push(ch);
        for _ in start..view.len() {
            byte_map.push(i);
        }
        prev_escape = false;
        backslashes = 0;
        i += ch.len_utf8();
    }
    byte_map.push(len);
    (view, byte_map)
}

fn find_unicode_lexical_spans(source: &str) -> Vec<(usize, usize, TokenKind)> {
    let (view, byte_map) = translate_unicode_view(source);
    let mut spans = Vec::new();
    let bytes = view.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        let rest = &view[i..];
        let b = bytes[i];

        // Block comment /* ... */
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            if i + 1 < len {
                i += 2;
                let rs = byte_map[start];
                let re = byte_map[i];
                if i - start > 1 || re - rs > 1 {
                    spans.push((rs, re, TokenKind::Comment));
                }
            }
            continue;
        }
        // Line comment // ...
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            let start = i;
            i += 2;
            while i < len && bytes[i] != b'\r' && bytes[i] != b'\n' {
                i += 1;
            }
            let rs = byte_map[start];
            let re = byte_map[i];
            if i - start > 1 || re - rs > 1 {
                spans.push((rs, re, TokenKind::Comment));
            }
            continue;
        }
        // Text block """ ... """
        if b == b'"' {
            if let Some(end) = match_java_text_block(rest) {
                let rs = byte_map[i];
                let re = byte_map[i + end];
                spans.push((rs, re, TokenKind::Code));
                i += end;
                continue;
            }
        }
        // Regular string or char literal
        if b == b'"' || b == b'\'' {
            let quote = b;
            let start = i;
            let mut j = i + 1;
            let mut closed = false;
            while j < len {
                if bytes[j] == b'\\' && j + 1 < len {
                    j += 2;
                    continue;
                }
                if bytes[j] == quote {
                    j += 1;
                    closed = true;
                    break;
                }
                if matches!(bytes[j], b'\r' | b'\n') {
                    break;
                }
                j += 1;
            }
            if closed {
                let rs = byte_map[start];
                let re = byte_map[j];
                if j - start > 1 || re - rs > 1 {
                    spans.push((rs, re, TokenKind::Code));
                }
                i = j;
                continue;
            }
        }
        // Escaped whitespace (\u0009, \u000a, \u000d, \u000c, \u0020)
        if matches!(b, b' ' | b'\t' | 0x0c | b'\r' | b'\n') {
            let rs = byte_map[i];
            let re = byte_map[i + 1];
            if re - rs > 1 {
                spans.push((rs, re, TokenKind::Whitespace));
            }
            i += 1;
            continue;
        }
        i += 1;
    }
    spans
}

fn tokenize_java_span(source: &str, out: &mut Vec<Token>) {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        let rest = &source[i..];
        let b = bytes[i];

        if b == b'\n' {
            out.push(Token::with_kind("\n", TokenKind::Newline));
            i += 1;
            continue;
        }
        if b == b'\r' {
            if i + 1 < len && bytes[i + 1] == b'\n' {
                out.push(Token::with_kind("\n", TokenKind::Newline));
                i += 2;
            } else {
                out.push(Token::with_kind("\r", TokenKind::Whitespace));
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
            out.push(Token::with_kind(&source[start..i], TokenKind::Whitespace));
            continue;
        }

        // Line comment //
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            let start = i;
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            out.push(Token::with_kind(&source[start..i], TokenKind::Comment));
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
            out.push(Token::with_kind(&source[start..i], TokenKind::Comment));
            continue;
        }

        // Preprocessor #... (shared clike_tokens matches # lines)
        if b == b'#' {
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
            out.push(Token::with_kind(&source[start..i], TokenKind::Preprocessor));
            continue;
        }

        // Java text block """..."""
        if b == b'"' {
            if let Some(end) = match_java_text_block(rest) {
                out.push(Token::new(&rest[..end]));
                i += end;
                continue;
            }
        }

        // String / char literal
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
            out.push(Token::new(&source[start..i]));
            continue;
        }

        // Wildcard generic type arguments <...>
        if b == b'<' {
            if let Some(end) = match_wildcard_type_arguments(rest) {
                out.push(Token::new(&rest[..end]));
                i += end;
                continue;
            }
        }

        // Numbers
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
                out.push(Token::new(&source[start..i]));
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
            out.push(Token::new(&source[start..i]));
            continue;
        }

        // Identifiers
        if let Some(ch) = rest.chars().next() {
            if is_ident_start(ch) {
                let start = i;
                i += ch.len_utf8();
                while i < len {
                    if let Some(next_ch) = source[i..].chars().next() {
                        if is_ident_continue(next_ch) {
                            i += next_ch.len_utf8();
                            continue;
                        }
                    }
                    break;
                }
                out.push(Token::new(&source[start..i]));
                continue;
            }
        }

        let multi = [
            "===", "!==", ">>>", "...", "&&", "||", "==", "!=", "<=", ">=", "=>", "->", "::",
            "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "++", "--", ".*", "->*",
        ]
        .iter()
        .find(|op| rest.starts_with(**op))
        .copied();
        if let Some(op) = multi {
            out.push(Token::new(op));
            i += op.len();
            continue;
        }

        let ch = rest.chars().next().expect("non-empty rest");
        out.push(Token::new(&rest[..ch.len_utf8()]));
        i += ch.len_utf8();
    }
}

pub fn tokenize_java(source: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let has_raw_delim = source.contains("\"\"\"");
    if source.contains("\\u") && (has_raw_delim || source.contains("u0022")) {
        let spans = find_unicode_lexical_spans(source);
        let mut cursor = 0;
        for (start, end, kind) in spans {
            if start < cursor {
                continue;
            }
            if start > cursor {
                tokenize_java_span(&source[cursor..start], &mut out);
            }
            let text = &source[start..end];
            if kind == TokenKind::Whitespace {
                out.push(Token::with_kind(text, TokenKind::Whitespace));
            } else if kind == TokenKind::Comment {
                out.push(Token::with_kind(text, TokenKind::Comment));
            } else {
                out.push(Token::new(text));
            }
            cursor = end;
        }
        if cursor < source.len() {
            tokenize_java_span(&source[cursor..], &mut out);
        }
        return out;
    }
    tokenize_java_span(source, &mut out);
    out
}

// =========================================================================
// TemplateIdentifierNestingStackStates (explicit state machine)
// =========================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
enum NestingState {
    Global,
    Dot,
    ReadNamespace,
    ReadAttribute { depth: usize },
    ReadNamespaceName { saved: Vec<String> },
}

struct JavaNesting {
    state: NestingState,
}

const NAMESPACE_SEPARATORS: &[&str] = &["<", ":", "final", "[", "extends", "implements"];

impl JavaNesting {
    fn new() -> Self {
        Self {
            state: NestingState::Global,
        }
    }

    fn feed(&mut self, token: &str, context: &mut AnalysisContext) {
        match &mut self.state {
            NestingState::Global => {
                if token == "." {
                    self.state = NestingState::Dot;
                } else if matches!(token, "struct" | "class" | "namespace" | "union") {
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
                    self.feed(token, context);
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
// JavaStates / JavaClassBodyStates / JavaFunctionBodyStates (explicit stack)
// =========================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
enum JavaState {
    Global,
    Decorator,
    PostDecorator,
    AnnotationArgs { depth: usize },
    ClassDecl,
    RecordParams,
    LocalRecordName,
    RecordCompactCtor,
    RecordCtorBody,
    New,
    NewParams { generic_depth: usize },
    Function,
    TemplateInName { depth: usize },
    Operator,
    OperatorNext,
    NameWithSpace,
    Dec { paren_depth: usize, bracket_stack: Vec<char> },
    DecToImp,
    ElementDefault,
    Throw { depth: usize },
    Throws,
    Noexcept,
    TrailingReturn,
    OldCParams,
    Attribute { depth: usize },
    // Wait for sub-state return
    AwaitingSubstate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReturnAction {
    None,
    EndMethodBody,
    EndNestedType,
    EndNewAnonymous,
    DecClassBodyBrace,
}

#[derive(Clone, Debug)]
enum FrameMode {
    TopLevel,
    FunctionBody {
        exit_with_brace_depth: bool,
        block_brace: i64,
        paren_depth: i64,
        brace_depth: i64,
        ignore_tokens: bool,
    },
    ClassBody {
        own_class_name: Option<String>,
        own_is_record: bool,
        enclosing_fn: Option<FunctionInfo>,
        pending_member: bool,
        pending_counts: (i64, i64, i64),
        after_static_keyword: bool,
        class_body_brace: i64,
        in_enum_constants: bool,
    },
}

#[derive(Clone, Debug)]
struct Frame {
    mode: FrameMode,
    state: JavaState,
    return_action: ReturnAction,
    class_name: Option<String>,
    is_record: bool,
    is_enum: bool,
    in_record_constructor: bool,
    in_method_body: bool,
    handling_dot_class: bool,
    handling_method_ref: bool,
    after_unqualified_annotation: bool,
    last_token: Option<String>,
}

impl Frame {
    fn top_level() -> Self {
        Self {
            mode: FrameMode::TopLevel,
            state: JavaState::Global,
            return_action: ReturnAction::None,
            class_name: None,
            is_record: false,
            is_enum: false,
            in_record_constructor: false,
            in_method_body: false,
            handling_dot_class: false,
            handling_method_ref: false,
            after_unqualified_annotation: false,
            last_token: None,
        }
    }

    fn function_body(exit_with_brace_depth: bool, return_action: ReturnAction) -> Self {
        Self {
            mode: FrameMode::FunctionBody {
                exit_with_brace_depth,
                block_brace: 0,
                paren_depth: 0,
                brace_depth: 0,
                ignore_tokens: false,
            },
            state: JavaState::Global,
            return_action,
            class_name: None,
            is_record: false,
            is_enum: false,
            in_record_constructor: false,
            in_method_body: true,
            handling_dot_class: false,
            handling_method_ref: false,
            after_unqualified_annotation: false,
            last_token: None,
        }
    }

    fn class_body(
        class_name: Option<String>,
        is_record: bool,
        is_enum: bool,
        enclosing_fn: Option<FunctionInfo>,
        return_action: ReturnAction,
    ) -> Self {
        Self {
            mode: FrameMode::ClassBody {
                own_class_name: class_name.clone(),
                own_is_record: is_record,
                enclosing_fn,
                pending_member: false,
                pending_counts: (0, 0, 0),
                after_static_keyword: false,
                class_body_brace: 0,
                in_enum_constants: is_enum,
            },
            state: JavaState::Global,
            return_action,
            class_name,
            is_record,
            is_enum,
            in_record_constructor: false,
            in_method_body: false,
            handling_dot_class: false,
            handling_method_ref: false,
            after_unqualified_annotation: false,
            last_token: None,
        }
    }
}

fn qualify_nested_signature(context: &mut AnalysisContext) {
    if !context.current_function.long_name.contains('.') {
        return;
    }
    let mut names: Vec<String> = Vec::new();
    let mut namespace = String::new();
    let prefix_length = context.with_namespace("").len();
    for scope in &context.nesting_stack {
        let mut name = match scope {
            Nesting::Bare => String::new(),
            Nesting::Function(n) => format!("{n}."),
            Nesting::Namespace(n) if n.is_empty() => String::new(),
            Nesting::Namespace(n) => format!("{n}::"),
        };
        if name.is_empty() {
            continue;
        }
        if !namespace.is_empty()
            && matches!(scope, Nesting::Function(_))
            && name.starts_with(&namespace)
        {
            name = name[namespace.len()..].to_owned();
        }
        names.push(name.clone());
        namespace = if matches!(scope, Nesting::Namespace(_)) {
            name
        } else {
            String::new()
        };
    }
    let prefix = names.concat();
    let long_name = &context.current_function.long_name;
    if long_name.len() >= prefix_length && prefix != long_name[..prefix_length] {
        context.current_function.long_name = format!("{prefix}{}", &long_name[prefix_length..]);
    }
}

fn current_enclosing_function(context: &AnalysisContext) -> Option<FunctionInfo> {
    if context.current_function.name != "*global*" {
        let in_fn = context
            .nesting_stack
            .iter()
            .any(|n| matches!(n, Nesting::Function(_)));
        if in_fn {
            return Some(context.current_function.clone());
        }
    }
    None
}

struct JavaMachine {
    stack: Vec<Frame>,
}

impl JavaMachine {
    fn new() -> Self {
        Self {
            stack: vec![Frame::top_level()],
        }
    }

    fn feed(&mut self, token: &str, context: &mut AnalysisContext) {
        self.dispatch(token, context);
        if let Some(frame) = self.stack.last_mut() {
            frame.last_token = Some(token.to_owned());
        }
    }

    fn pop_frame(&mut self, context: &mut AnalysisContext) {
        let Some(popped) = self.stack.pop() else {
            return;
        };
        if let FrameMode::ClassBody {
            enclosing_fn: Some(enclosing),
            pending_member,
            pending_counts: (t, l, c),
            ..
        } = popped.mode
        {
            if pending_member {
                let candidate = std::mem::replace(&mut context.current_function, enclosing);
                context.current_function.token_count += t + candidate.token_count - 1;
                context.current_function.nloc += l + candidate.nloc - 1;
                context.current_function.cyclomatic_complexity +=
                    c + candidate.cyclomatic_complexity - 1;
                context.current_function.end_line = candidate.end_line;
            }
        }
        if let Some(parent) = self.stack.last_mut() {
            match popped.return_action {
                ReturnAction::EndMethodBody => {
                    parent.in_method_body = false;
                    parent.state = JavaState::Global;
                }
                ReturnAction::EndNestedType => {
                    if let FrameMode::ClassBody {
                        own_class_name,
                        own_is_record,
                        ..
                    } = &parent.mode
                    {
                        parent.class_name = own_class_name.clone();
                        parent.is_record = *own_is_record;
                    }
                    parent.state = JavaState::Global;
                }
                ReturnAction::EndNewAnonymous => {
                    parent.state = JavaState::Global;
                }
                ReturnAction::DecClassBodyBrace => {
                    if let FrameMode::ClassBody {
                        class_body_brace, ..
                    } = &mut parent.mode
                    {
                        *class_body_brace -= 1;
                    }
                    parent.state = JavaState::Global;
                }
                ReturnAction::None => {
                    if parent.state == JavaState::AwaitingSubstate {
                        parent.state = JavaState::Global;
                    }
                }
            }
        }
    }

    fn dispatch(&mut self, token: &str, context: &mut AnalysisContext) {
        let mut current = token.to_owned();
        loop {
            let tok = current.as_str();
            let Some(frame) = self.stack.last() else {
                return;
            };
            let state = frame.state.clone();
            let is_fn_body = matches!(frame.mode, FrameMode::FunctionBody { .. });
            let is_cls_body = matches!(frame.mode, FrameMode::ClassBody { .. });

            if state == JavaState::Global {
                if is_fn_body {
                    if let Some(next_tok) = self.step_function_body_global(tok, context) {
                        current = next_tok;
                        continue;
                    }
                    return;
                }
                if is_cls_body {
                    if let Some(next_tok) = self.step_class_body_global(tok, context) {
                        current = next_tok;
                        continue;
                    }
                    return;
                }
                if let Some(next_tok) = self.step_base_global(tok, context) {
                    current = next_tok;
                    continue;
                }
                return;
            }

            if let Some(next_tok) = self.step_non_global(state, tok, context) {
                current = next_tok;
                continue;
            }
            return;
        }
    }

    fn consume_expression_tokens(&mut self, tok: &str) -> bool {
        let frame = self.stack.last_mut().expect("frame");
        if tok == "::" {
            frame.handling_method_ref = true;
            return true;
        }
        if frame.handling_method_ref {
            frame.handling_method_ref = false;
            return true;
        }
        if tok == "." && !frame.handling_dot_class {
            frame.handling_dot_class = true;
            return true;
        }
        if frame.handling_dot_class {
            frame.handling_dot_class = false;
            if tok == "class" {
                return true;
            }
        }
        false
    }

    fn try_start_a_class(&mut self, tok: &str, after_unqualified_annotation: bool) -> bool {
        let frame = self.stack.last_mut().expect("frame");
        if matches!(tok, "class" | "enum" | "interface") {
            frame.after_unqualified_annotation = false;
            frame.class_name = None;
            frame.is_record = false;
            frame.is_enum = tok == "enum";
            frame.in_record_constructor = false;
            frame.state = JavaState::ClassDecl;
            return true;
        }
        if tok == "record" {
            if frame.in_method_body {
                frame.state = JavaState::LocalRecordName;
                return true;
            }
            if !java_record_begins_type_declaration(
                frame.last_token.as_deref(),
                after_unqualified_annotation,
            ) {
                frame.after_unqualified_annotation = false;
                return false;
            }
            frame.after_unqualified_annotation = false;
            frame.class_name = None;
            frame.is_record = true;
            frame.is_enum = false;
            frame.in_record_constructor = false;
            frame.state = JavaState::ClassDecl;
            return true;
        }
        false
    }

    fn start_function(&mut self, name: &str, context: &mut AnalysisContext) {
        let frame = self.stack.last_mut().expect("frame");
        if let FrameMode::ClassBody {
            enclosing_fn,
            pending_member,
            ..
        } = &mut frame.mode
        {
            if enclosing_fn.is_some() && !*pending_member {
                // Save latest enclosing function state before try_new_function replaces current_function
                if context.current_function.name != "*global*" {
                    *enclosing_fn = Some(context.current_function.clone());
                }
            }
            *pending_member = enclosing_fn.is_some();
        }
        context.try_new_function(name);
        frame.state = JavaState::Function;
        if let Some(class_name) = &frame.class_name {
            context.current_function.name = format!("{class_name}::{name}");
        }
    }

    fn try_new_function(&mut self, name: &str, context: &mut AnalysisContext) {
        let frame = self.stack.last_mut().expect("frame");
        if let FrameMode::ClassBody {
            in_enum_constants,
            class_body_brace,
            ..
        } = &frame.mode
        {
            if *in_enum_constants && *class_body_brace == 1 {
                return;
            }
        }
        if frame.is_record && frame.class_name.as_deref() == Some(name) {
            frame.in_record_constructor = true;
            frame.state = JavaState::RecordCompactCtor;
            return;
        }
        self.start_function(name, context);
    }

    fn step_base_global(&mut self, tok: &str, context: &mut AnalysisContext) -> Option<String> {
        if self.consume_expression_tokens(tok) {
            return None;
        }
        let use_after_ann = self.stack.last().unwrap().after_unqualified_annotation;
        if tok != "record" {
            self.stack.last_mut().unwrap().after_unqualified_annotation = false;
        }
        if tok == "@" {
            self.stack.last_mut().unwrap().state = JavaState::Decorator;
            return None;
        }
        if self.try_start_a_class(tok, use_after_ann) {
            return None;
        }
        if is_java_statement_keyword(tok) {
            return None;
        }
        if !self.stack.last().unwrap().in_record_constructor {
            if tok
                .chars()
                .next()
                .is_some_and(|c| c.is_alphabetic() || matches!(c, '_' | '~'))
            {
                self.try_new_function(tok, context);
            }
        }
        None
    }

    fn step_function_body_global(
        &mut self,
        tok: &str,
        context: &mut AnalysisContext,
    ) -> Option<String> {
        // Mirror @read_inside_brackets_then("{}", ...) & @read_inside_brackets_then("()", ...)
        if let FrameMode::FunctionBody {
            brace_depth,
            paren_depth,
            ..
        } = &mut self.stack.last_mut().unwrap().mode
        {
            if tok == "{" {
                *brace_depth += 1;
            } else if tok == "}" {
                *brace_depth -= 1;
            } else if tok == "(" {
                *paren_depth += 1;
            } else if tok == ")" {
                *paren_depth -= 1;
            }
        }

        if self.consume_expression_tokens(tok) {
            return None;
        }
        let use_after_ann = self.stack.last().unwrap().after_unqualified_annotation;
        if tok != "record" {
            self.stack.last_mut().unwrap().after_unqualified_annotation = false;
        }
        if self.try_start_a_class(tok, use_after_ann) {
            return None;
        }
        if let FrameMode::FunctionBody { ignore_tokens, .. } =
            &mut self.stack.last_mut().unwrap().mode
        {
            if *ignore_tokens {
                *ignore_tokens = false;
                return None;
            }
        }
        if tok == "new" {
            self.stack.last_mut().unwrap().state = JavaState::NewParams { generic_depth: 0 };
            return None;
        }

        let should_return = if let FrameMode::FunctionBody {
            exit_with_brace_depth,
            block_brace,
            paren_depth,
            ..
        } = &mut self.stack.last_mut().unwrap().mode
        {
            if *exit_with_brace_depth {
                if tok == "{" {
                    *block_brace += 1;
                } else if tok == "}" {
                    *block_brace -= 1;
                }
                matches!(tok, "{" | "}") && *block_brace == 0
            } else {
                *paren_depth == 0
            }
        } else {
            false
        };
        if should_return {
            self.pop_frame(context);
        }
        None
    }

    fn step_class_body_global(
        &mut self,
        tok: &str,
        context: &mut AnalysisContext,
    ) -> Option<String> {
        let pending = matches!(
            &self.stack.last().unwrap().mode,
            FrameMode::ClassBody {
                pending_member: true,
                ..
            }
        );
        if !pending {
            return self.read_class_member(tok, context);
        }

        // Restore enclosing function and accumulate candidate's counts.
        // Keep `enclosing_fn` populated as `Some(...)` so `start_function` inside
        // `read_class_member` still knows an enclosing method owns this class body.
        let frame_idx = self.stack.len() - 1;
        let (candidate_end_line, saved_counts) = {
            let FrameMode::ClassBody {
                enclosing_fn,
                pending_member,
                pending_counts,
                ..
            } = &mut self.stack[frame_idx].mode
            else {
                unreachable!()
            };
            let enclosing = enclosing_fn.clone().expect("enclosing function");
            let candidate = std::mem::replace(&mut context.current_function, enclosing);
            *pending_member = false;
            pending_counts.0 += candidate.token_count - 1;
            pending_counts.1 += candidate.nloc - 1;
            pending_counts.2 += candidate.cyclomatic_complexity - 1;
            (candidate.end_line, *pending_counts)
        };

        let next = self.read_class_member(tok, context);

        if self.stack.len() <= frame_idx {
            // ClassBody itself popped on `}` — context.current_function IS the enclosing function!
            let (t, l, c) = saved_counts;
            context.current_function.token_count += t;
            context.current_function.nloc += l;
            context.current_function.cyclomatic_complexity += c;
            context.current_function.end_line = candidate_end_line;
        } else if let FrameMode::ClassBody {
            enclosing_fn,
            pending_member,
            pending_counts,
            ..
        } = &mut self.stack[frame_idx].mode
        {
            if !*pending_member {
                let (t, l, c) = *pending_counts;
                context.current_function.token_count += t;
                context.current_function.nloc += l;
                context.current_function.cyclomatic_complexity += c;
                context.current_function.end_line = candidate_end_line;
                *pending_counts = (0, 0, 0);
                *enclosing_fn = Some(context.current_function.clone());
            }
        }
        next
    }

    fn read_class_member(&mut self, tok: &str, context: &mut AnalysisContext) -> Option<String> {
        let after_static = matches!(
            &self.stack.last().unwrap().mode,
            FrameMode::ClassBody {
                after_static_keyword: true,
                ..
            }
        );
        if after_static {
            if let FrameMode::ClassBody {
                after_static_keyword,
                class_body_brace,
                ..
            } = &mut self.stack.last_mut().unwrap().mode
            {
                *after_static_keyword = false;
                if tok == "{" {
                    *class_body_brace += 1;
                    self.stack.push(Frame::function_body(
                        true,
                        ReturnAction::DecClassBodyBrace,
                    ));
                    return Some(tok.to_owned());
                }
            }
            self.step_base_global("static", context);
            self.step_base_global(tok, context);
            let done = matches!(
                &self.stack.last().unwrap().mode,
                FrameMode::ClassBody {
                    class_body_brace: 0,
                    ..
                }
            );
            if tok == "}" && done {
                self.pop_frame(context);
            }
            return None;
        }

        if tok == ";" {
            if let FrameMode::ClassBody {
                class_body_brace,
                in_enum_constants,
                ..
            } = &mut self.stack.last_mut().unwrap().mode
            {
                if *class_body_brace == 1 {
                    *in_enum_constants = false;
                }
            }
        }

        if tok == "static" {
            if let FrameMode::ClassBody {
                after_static_keyword,
                ..
            } = &mut self.stack.last_mut().unwrap().mode
            {
                *after_static_keyword = true;
            }
            return None;
        }

        // Instance initializer block: `{` after `{`, `}`, or `;`
        let last_is_delim = matches!(
            self.stack.last().unwrap().last_token.as_deref(),
            Some("{" | "}" | ";")
        );
        if tok == "{" && last_is_delim {
            if let FrameMode::ClassBody {
                class_body_brace, ..
            } = &mut self.stack.last_mut().unwrap().mode
            {
                *class_body_brace += 1;
            }
            self.stack.push(Frame::function_body(
                true,
                ReturnAction::DecClassBodyBrace,
            ));
            return Some(tok.to_owned());
        }

        if tok == "new" {
            self.stack.last_mut().unwrap().state = JavaState::NewParams { generic_depth: 0 };
            return None;
        }

        self.step_base_global(tok, context);
        let should_pop = if let Some(frame) = self.stack.last_mut() {
            if let FrameMode::ClassBody {
                class_body_brace, ..
            } = &mut frame.mode
            {
                if tok == "{" {
                    *class_body_brace += 1;
                } else if tok == "}" {
                    *class_body_brace -= 1;
                }
                tok == "}" && *class_body_brace == 0
            } else {
                false
            }
        } else {
            false
        };
        if should_pop {
            self.pop_frame(context);
        }
        None
    }

    fn step_non_global(
        &mut self,
        state: JavaState,
        tok: &str,
        context: &mut AnalysisContext,
    ) -> Option<String> {
        match state {
            JavaState::Global => None,
            JavaState::Decorator => {
                self.stack.last_mut().unwrap().state = JavaState::PostDecorator;
                None
            }
            JavaState::PostDecorator => {
                if tok == "." {
                    self.stack.last_mut().unwrap().state = JavaState::Decorator;
                    None
                } else if tok == "(" {
                    self.stack.last_mut().unwrap().state = JavaState::AnnotationArgs { depth: 0 };
                    Some(tok.to_owned())
                } else {
                    let frame = self.stack.last_mut().unwrap();
                    frame.after_unqualified_annotation = true;
                    frame.state = JavaState::Global;
                    Some(tok.to_owned())
                }
            }
            JavaState::AnnotationArgs { mut depth } => {
                if tok == "(" {
                    depth += 1;
                } else if tok == ")" {
                    depth = depth.saturating_sub(1);
                }
                self.stack.last_mut().unwrap().state = if depth == 0 {
                    JavaState::Global
                } else {
                    JavaState::AnnotationArgs { depth }
                };
                None
            }
            JavaState::ClassDecl => {
                if tok == "{" {
                    let (cname, is_rec, is_en) = {
                        let f = self.stack.last_mut().unwrap();
                        f.state = JavaState::AwaitingSubstate;
                        (f.class_name.clone(), f.is_record, f.is_enum)
                    };
                    let enclosing = current_enclosing_function(context);
                    self.stack.push(Frame::class_body(
                        cname,
                        is_rec,
                        is_en,
                        enclosing,
                        ReturnAction::EndNestedType,
                    ));
                    return Some(tok.to_owned());
                } else if tok == "(" {
                    self.stack.last_mut().unwrap().state = JavaState::RecordParams;
                } else if tok.chars().next().is_some_and(|c| c.is_alphabetic()) {
                    let f = self.stack.last_mut().unwrap();
                    if f.class_name.is_none() {
                        f.class_name = Some(tok.to_owned());
                    }
                }
                None
            }
            JavaState::RecordParams => {
                if tok == ")" {
                    self.stack.last_mut().unwrap().state = JavaState::ClassDecl;
                }
                None
            }
            JavaState::LocalRecordName => {
                let is_name = tok != "instanceof"
                    && tok
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_alphabetic() || c == '_');
                let f = self.stack.last_mut().unwrap();
                if is_name {
                    f.class_name = None;
                    f.is_record = true;
                    f.is_enum = false;
                    f.in_record_constructor = false;
                    f.state = JavaState::ClassDecl;
                } else {
                    f.state = JavaState::Global;
                }
                Some(tok.to_owned())
            }
            JavaState::RecordCompactCtor => {
                if tok == "{" {
                    self.stack.last_mut().unwrap().state = JavaState::RecordCtorBody;
                    return None;
                }
                let cname = {
                    let f = self.stack.last_mut().unwrap();
                    f.in_record_constructor = false;
                    f.class_name.clone()
                };
                if tok == "(" {
                    if let Some(name) = cname {
                        self.start_function(&name, context);
                    }
                } else {
                    self.stack.last_mut().unwrap().state = JavaState::Global;
                }
                Some(tok.to_owned())
            }
            JavaState::RecordCtorBody => {
                if tok == "}" {
                    let f = self.stack.last_mut().unwrap();
                    f.in_record_constructor = false;
                    f.state = JavaState::Global;
                }
                None
            }
            JavaState::New => {
                self.stack.last_mut().unwrap().state = JavaState::NewParams { generic_depth: 0 };
                None
            }
            JavaState::NewParams { mut generic_depth } => {
                if generic_depth > 0 || tok.starts_with('<') {
                    let opens = tok.matches('<').count();
                    let closes = tok.matches('>').count();
                    generic_depth = (generic_depth + opens).saturating_sub(closes);
                    self.stack.last_mut().unwrap().state = JavaState::NewParams { generic_depth };
                    return None;
                }
                if tok == "(" {
                    self.stack.push(Frame::function_body(false, ReturnAction::None));
                    return Some(tok.to_owned());
                }
                if tok == "{" {
                    self.stack.last_mut().unwrap().state = JavaState::AwaitingSubstate;
                    let enclosing = current_enclosing_function(context);
                    self.stack.push(Frame::class_body(
                        Some("(anonymous)".to_owned()),
                        false,
                        false,
                        enclosing,
                        ReturnAction::EndNewAnonymous,
                    ));
                    return Some(tok.to_owned());
                }
                if tok == "."
                    || tok
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_alphabetic() || c == '_')
                {
                    return None;
                }
                self.stack.last_mut().unwrap().state = JavaState::Global;
                Some(tok.to_owned())
            }
            JavaState::Function => {
                if tok == "(" {
                    self.stack.last_mut().unwrap().state = JavaState::Dec {
                        paren_depth: 0,
                        bracket_stack: Vec::new(),
                    };
                    Some(tok.to_owned())
                } else if tok == "::" {
                    context.add_to_function_name(tok);
                    self.stack.last_mut().unwrap().state = JavaState::NameWithSpace;
                    None
                } else if tok == "<" {
                    self.stack.last_mut().unwrap().state = JavaState::TemplateInName { depth: 0 };
                    Some(tok.to_owned())
                } else {
                    self.stack.last_mut().unwrap().state = JavaState::Global;
                    Some(tok.to_owned())
                }
            }
            JavaState::TemplateInName { mut depth } => {
                if tok == "<" {
                    depth += 1;
                } else if tok == ">" {
                    depth = depth.saturating_sub(1);
                }
                context.add_to_function_name(tok);
                self.stack.last_mut().unwrap().state = if depth == 0 {
                    JavaState::Function
                } else {
                    JavaState::TemplateInName { depth }
                };
                None
            }
            JavaState::Operator => {
                context.add_to_function_name(&format!(" {tok}"));
                self.stack.last_mut().unwrap().state = if tok != "(" {
                    JavaState::OperatorNext
                } else {
                    JavaState::Operator
                };
                None
            }
            JavaState::OperatorNext => {
                if tok == "(" {
                    self.stack.last_mut().unwrap().state = JavaState::Function;
                    Some(tok.to_owned())
                } else if matches!(tok, ";" | "{" | "}") {
                    self.stack.last_mut().unwrap().state = JavaState::Global;
                    Some(tok.to_owned())
                } else {
                    context.add_to_function_name(&format!(" {tok}"));
                    None
                }
            }
            JavaState::NameWithSpace => {
                self.stack.last_mut().unwrap().state = if tok == "operator" {
                    JavaState::Operator
                } else {
                    JavaState::Function
                };
                context.add_to_function_name(tok);
                None
            }
            JavaState::Dec {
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
                self.stack.last_mut().unwrap().state = if aborted {
                    JavaState::Global
                } else if paren_depth == 0 {
                    JavaState::DecToImp
                } else {
                    JavaState::Dec {
                        paren_depth,
                        bracket_stack,
                    }
                };
                None
            }
            JavaState::DecToImp => {
                if tok == "default" {
                    self.stack.last_mut().unwrap().state = JavaState::ElementDefault;
                    return None;
                }
                if tok == ":" {
                    self.stack.last_mut().unwrap().state = JavaState::Global;
                    return Some(tok.to_owned());
                }
                if matches!(tok, "const" | "&" | "&&") {
                    context.add_to_long_name(&format!(" {tok}"));
                    None
                } else if tok == "throw" {
                    self.stack.last_mut().unwrap().state = JavaState::Throw { depth: 0 };
                    None
                } else if tok == "throws" {
                    self.stack.last_mut().unwrap().state = JavaState::Throws;
                    None
                } else if tok == "->" {
                    self.stack.last_mut().unwrap().state = JavaState::TrailingReturn;
                    None
                } else if tok == "noexcept" {
                    self.stack.last_mut().unwrap().state = JavaState::Noexcept;
                    None
                } else if tok == "(" {
                    let long_name = context.current_function.long_name.clone();
                    self.try_new_function(&long_name, context);
                    Some(tok.to_owned())
                } else if tok == "{" {
                    // Entering method implementation!
                    // If inside ClassBody with a saved enclosing function, push enclosing onto stacked_functions
                    // so pop_nesting restores it cleanly when this method finishes!
                    let frame = self.stack.last_mut().unwrap();
                    if let FrameMode::ClassBody {
                        enclosing_fn,
                        pending_member,
                        pending_counts,
                        ..
                    } = &mut frame.mode
                    {
                        *pending_member = false;
                        *pending_counts = (0, 0, 0);
                        if let Some(enclosing) = enclosing_fn.clone() {
                            context.stacked_functions.push(enclosing);
                        }
                    }
                    context.confirm_new_function();
                    qualify_nested_signature(context);
                    frame.in_method_body = true;
                    frame.state = JavaState::AwaitingSubstate;
                    self.stack.push(Frame::function_body(
                        true,
                        ReturnAction::EndMethodBody,
                    ));
                    Some(tok.to_owned())
                } else if tok == "[" {
                    self.stack.last_mut().unwrap().state = JavaState::Attribute { depth: 0 };
                    Some(tok.to_owned())
                } else if !tok
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_alphabetic() || c == '_')
                {
                    context.abandon_declaration();
                    self.stack.last_mut().unwrap().state = JavaState::Global;
                    Some(tok.to_owned())
                } else {
                    self.stack.last_mut().unwrap().state = JavaState::OldCParams;
                    None
                }
            }
            JavaState::ElementDefault => {
                if tok == ";" {
                    self.stack.last_mut().unwrap().state = JavaState::Global;
                }
                None
            }
            JavaState::Throw { mut depth } => {
                if tok == "(" {
                    depth += 1;
                } else if tok == ")" {
                    depth = depth.saturating_sub(1);
                }
                self.stack.last_mut().unwrap().state = if depth == 0 {
                    JavaState::DecToImp
                } else {
                    JavaState::Throw { depth }
                };
                None
            }
            JavaState::Throws | JavaState::TrailingReturn => {
                if matches!(tok, ";" | "{") {
                    self.stack.last_mut().unwrap().state = JavaState::DecToImp;
                    Some(tok.to_owned())
                } else {
                    None
                }
            }
            JavaState::Noexcept => {
                self.stack.last_mut().unwrap().state = if tok == "(" {
                    JavaState::Throw { depth: 0 }
                } else {
                    JavaState::DecToImp
                };
                Some(tok.to_owned())
            }
            JavaState::OldCParams => {
                if tok == "{" {
                    self.stack.last_mut().unwrap().state = JavaState::DecToImp;
                    Some(tok.to_owned())
                } else if tok == ";" {
                    self.stack.last_mut().unwrap().state = JavaState::Global;
                    Some(tok.to_owned())
                } else {
                    None
                }
            }
            JavaState::Attribute { mut depth } => {
                if tok == "[" {
                    depth += 1;
                } else if tok == "]" {
                    depth = depth.saturating_sub(1);
                }
                self.stack.last_mut().unwrap().state = if depth == 0 {
                    JavaState::DecToImp
                } else {
                    JavaState::Attribute { depth }
                };
                None
            }
            JavaState::AwaitingSubstate => None,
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
    let mut machine = JavaMachine::new();
    let mut nesting = JavaNesting::new();
    let mut tilde = false;

    for token in tokens {
        if token.kind == TokenKind::Preprocessor {
            if let Some((directive, remainder)) = parse_macro(&token.text) {
                match directive {
                    "if" | "ifdef" | "elif" => context.add_condition(1),
                    "include" => {
                        for synthetic in [
                            Token::new("#include"),
                            Token::new(if remainder.is_empty() {
                                "\"\""
                            } else {
                                remainder
                            }),
                        ] {
                            if let Some(processed) = context.process_token_ref(&synthetic) {
                                let t = processed.text.as_str();
                                machine.feed(t, context);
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
        if token.is_newline() || token.is_comment() {
            let _ = context.process_token_ref(&token);
            continue;
        }
        if token.is_whitespace() {
            continue;
        }
        if tilde {
            tilde = false;
            let combined = Token::new(format!("~{}", token.text));
            if let Some(processed) = context.process_token_ref(&combined) {
                let t = processed.text.as_str();
                machine.feed(t, context);
                nesting.feed(t, context);
            }
            continue;
        }
        if token.text == "~" {
            tilde = true;
            continue;
        }
        let Some(processed) = context.process_token_ref(&token) else {
            continue;
        };
        let t = processed.text.as_str();
        machine.feed(t, context);
        nesting.feed(t, context);
    }

    Ok(())
}
