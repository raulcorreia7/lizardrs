use crate::domain::context::AnalysisContext;
use crate::domain::lang::ReaderSpec;
use crate::domain::lang::let_item::{ArmTracker, fold_into_enclosing_function};
use crate::lex::{Token, TokenKind};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["fs", "fsx"],
    language_names: &["fsharp"],
    conditions: &["if", "elif", "for", "while", "&&", "||"],
    tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

fn is_operator_byte(b: u8) -> bool {
    matches!(
        b,
        b'!' | b'%'
            | b'&'
            | b'*'
            | b'+'
            | b'-'
            | b'.'
            | b'/'
            | b':'
            | b'<'
            | b'='
            | b'>'
            | b'?'
            | b'@'
            | b'^'
            | b'|'
            | b'~'
    )
}

fn is_operator(token: &str) -> bool {
    !token.is_empty() && token.bytes().all(is_operator_byte)
}

fn tokenize(source: &str) -> Vec<Token> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut raw = Vec::with_capacity(len / 4);
    let mut i = 0;

    while i < len {
        let b = bytes[i];

        // Nested F# block comment (* ... *)
        if b == b'(' && i + 1 < len && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            let mut depth = 1usize;
            while i < len && depth > 0 {
                if bytes[i] == b'(' && i + 1 < len && bytes[i + 1] == b'*' {
                    depth += 1;
                    i += 2;
                } else if bytes[i] == b'*' && i + 1 < len && bytes[i + 1] == b')' {
                    depth -= 1;
                    i += 2;
                } else if bytes[i] == b'"' {
                    i += 1;
                    while i < len {
                        if bytes[i] == b'\\' && i + 1 < len {
                            i += 2;
                        } else if bytes[i] == b'"' {
                            i += 1;
                            break;
                        } else {
                            i += 1;
                        }
                    }
                } else {
                    i += 1;
                }
            }
            raw.push(Token::with_kind(&source[start..i], TokenKind::Comment));
            continue;
        }

        // Line comment // ... (including /// doc comments)
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            let start = i;
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            raw.push(Token::with_kind(&source[start..i], TokenKind::Comment));
            continue;
        }

        if b == b'\n' {
            raw.push(Token::newline());
            i += 1;
            continue;
        }

        if b == b' ' || b == b'\t' || b == b'\r' {
            let start = i;
            while i < len && (bytes[i] == b' ' || bytes[i] == b'\t' || bytes[i] == b'\r') {
                i += 1;
            }
            raw.push(Token::with_kind(&source[start..i], TokenKind::Whitespace));
            continue;
        }

        // Triple-quoted string """..."""
        if b == b'"' && i + 2 < len && bytes[i + 1] == b'"' && bytes[i + 2] == b'"' {
            let start = i;
            i += 3;
            while i + 2 < len && !(bytes[i] == b'"' && bytes[i + 1] == b'"' && bytes[i + 2] == b'"')
            {
                i += 1;
            }
            i = if i + 2 < len { i + 3 } else { len };
            raw.push(Token::new(&source[start..i]));
            continue;
        }

        // Verbatim string @"..." ("" escapes a quote)
        if b == b'@' && i + 1 < len && bytes[i + 1] == b'"' {
            let start = i;
            i += 2;
            while i < len {
                if bytes[i] == b'"' {
                    if i + 1 < len && bytes[i + 1] == b'"' {
                        i += 2;
                    } else {
                        i += 1;
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            raw.push(Token::new(&source[start..i]));
            continue;
        }

        // Standard string literal "..."
        if b == b'"' {
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                } else if bytes[i] == b'"' {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            raw.push(Token::new(&source[start..i]));
            continue;
        }

        // Double-backtick identifier ``...``
        if b == b'`' && i + 1 < len && bytes[i + 1] == b'`' {
            let start = i;
            i += 2;
            while i + 1 < len && !(bytes[i] == b'`' && bytes[i + 1] == b'`') {
                i += 1;
            }
            i = if i + 1 < len { i + 2 } else { len };
            raw.push(Token::new(&source[start..i]));
            continue;
        }

        // Char literal 'a' or '\n' vs generic tick 'a
        if b == b'\'' {
            if i + 2 < len
                && bytes[i + 1] != b'\\'
                && bytes[i + 1] != b'\''
                && bytes[i + 1] != b'\n'
                && bytes[i + 2] == b'\''
            {
                raw.push(Token::new(&source[i..i + 3]));
                i += 3;
                continue;
            }
            if i + 3 < len && bytes[i + 1] == b'\\' && bytes[i + 3] == b'\'' {
                raw.push(Token::new(&source[i..i + 4]));
                i += 4;
                continue;
            }
            raw.push(Token::new("'"));
            i += 1;
            continue;
        }

        // Delimiters that must NOT be merged with adjacent operators: (), [], [|, |], [<, >]
        if i + 1 < len {
            match &bytes[i..i + 2] {
                b"()" | b"[]" | b"[|" | b"|]" | b"[<" | b">]" => {
                    raw.push(Token::new(&source[i..i + 2]));
                    i += 2;
                    continue;
                }
                _ => {}
            }
        }

        // Single non-operator brackets / comma / semicolon / hash
        if matches!(
            b,
            b'(' | b')' | b'[' | b']' | b'{' | b'}' | b',' | b';' | b'#'
        ) {
            raw.push(Token::new(&source[i..i + 1]));
            i += 1;
            continue;
        }

        // Operator run (matching Pygments + fsharp_tokens join_fragments on is_operator)
        if is_operator_byte(b) {
            let start = i;
            while i < len && is_operator_byte(bytes[i]) {
                // Stop before `>]` attribute closer!
                if bytes[i] == b'>' && i + 1 < len && bytes[i + 1] == b']' {
                    if i == start {
                        break;
                    }
                    break;
                }
                // Stop before `//` comment or `@"` verbatim string!
                if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
                    break;
                }
                if bytes[i] == b'@' && i + 1 < len && bytes[i + 1] == b'"' {
                    break;
                }
                i += 1;
            }
            if i > start {
                raw.push(Token::new(&source[start..i]));
                continue;
            }
        }

        // Identifier / keyword
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            i += 1;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'\'')
            {
                i += 1;
            }
            raw.push(Token::new(&source[start..i]));
            continue;
        }

        // Number literal
        if b.is_ascii_digit() {
            let start = i;
            i += 1;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            raw.push(Token::new(&source[start..i]));
            continue;
        }

        let ch = source[i..].chars().next().expect("valid utf-8");
        let ch_len = ch.len_utf8();
        raw.push(Token::new(&source[i..i + ch_len]));
        i += ch_len;
    }

    // Filter out `#` directive lines (preserving their trailing `\n`), matching `_mark_line_starts`.
    let mut out = Vec::with_capacity(raw.len());
    let mut at_line_start = true;
    let mut in_directive = false;
    for token in raw {
        if token.is_newline() {
            at_line_start = true;
            in_directive = false;
            out.push(token);
        } else if in_directive {
            continue;
        } else if token.is_whitespace() || token.is_comment() {
            out.push(token);
        } else {
            if at_line_start && token.text == "#" {
                in_directive = true;
                continue;
            }
            at_line_start = false;
            out.push(token);
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OffsideKind {
    Type,
    Container,
    Item,
}

struct OffsideItems {
    items: Vec<(usize, OffsideKind)>,
    sibling: Option<(usize, OffsideKind)>,
}

impl OffsideItems {
    fn new() -> Self {
        Self {
            items: Vec::new(),
            sibling: None,
        }
    }

    fn kind(&self, column: usize, heading: &str) -> OffsideKind {
        if heading == "type"
            || (heading == "and" && self.sibling == Some((column, OffsideKind::Type)))
        {
            return OffsideKind::Type;
        }
        if matches!(heading, "type" | "module" | "namespace") {
            OffsideKind::Container
        } else {
            OffsideKind::Item
        }
    }

    fn starts_item(&mut self, column: usize, heading: &str) -> bool {
        self.sibling = None;
        while self.items.last().is_some_and(|&(col, _)| column <= col) {
            self.sibling = self.items.pop();
        }
        if self.sibling.is_none()
            && self
                .items
                .last()
                .is_some_and(|&(_, kind)| kind == OffsideKind::Item)
        {
            return false;
        }
        let k = self.kind(column, heading);
        self.items.push((column, k));
        true
    }

    fn reheaded(&mut self, heading: &str) {
        if let Some((col, _)) = self.items.last().copied() {
            let k = self.kind(col, heading);
            if let Some(last) = self.items.last_mut() {
                last.1 = k;
            }
        }
    }

    fn in_container(&self) -> bool {
        self.items
            .last()
            .is_some_and(|&(_, kind)| kind != OffsideKind::Item)
    }
}

fn is_opener(token: &str) -> bool {
    matches!(token, "(" | "[" | "{" | "[|" | "[<")
}

fn is_closer(token: &str) -> bool {
    matches!(token, ")" | "]" | "}" | "|]" | ">]")
}

fn is_modifier(token: &str) -> bool {
    matches!(
        token,
        "rec" | "inline" | "private" | "internal" | "public" | "mutable"
    )
}

fn is_let_heading(token: &str) -> bool {
    matches!(token, "let" | "and")
}

fn is_member_heading(token: &str) -> bool {
    matches!(token, "member" | "override" | "default" | "static")
}

fn is_binding(token: &str) -> bool {
    is_let_heading(token) || is_member_heading(token)
}

fn is_heading(token: &str) -> bool {
    is_binding(token) || matches!(token, "type" | "module" | "namespace")
}

fn is_fsharp_name(token: &str) -> bool {
    token
        .chars()
        .next()
        .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '`')
}

fn angle_change(token: &str) -> isize {
    if token == "<" {
        return 1;
    }
    if is_operator(token) && token.starts_with('>') {
        let stripped = token.trim_start_matches('>');
        return stripped.len() as isize - token.len() as isize;
    }
    0
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum State {
    Global,
    Member,
    MemberDot(String),
    Name,
    Params,
    Generics,
    BracketedParam,
    Annotation,
    BodyStart,
}

struct FSharpMachine {
    state: State,
    depth: usize,
    items: OffsideItems,
    lambda_heads: bool,
    prev_line: i64,
    last_token: Option<String>,
    candidate: bool,
    has_params: bool,
    angles: isize,
    attribute_item: bool,
    arms: ArmTracker,
}

impl FSharpMachine {
    fn new() -> Self {
        Self {
            state: State::Global,
            depth: 0,
            items: OffsideItems::new(),
            lambda_heads: false,
            prev_line: 0,
            last_token: None,
            candidate: false,
            has_params: false,
            angles: 0,
            attribute_item: false,
            arms: ArmTracker::new(),
        }
    }

    fn starts_item(&mut self, token: &str, line_start_col: Option<usize>) -> bool {
        if self.depth != 0 {
            return false;
        }
        if self.attribute_item && self.last_token.as_deref() == Some(">]") && is_heading(token) {
            self.items.reheaded(token);
            return true;
        }
        if let Some(col) = line_start_col {
            return !is_operator(token) && self.items.starts_item(col, token);
        }
        false
    }

    fn drop_item(&mut self, context: &mut AnalysisContext) {
        fold_into_enclosing_function(context);
        self.candidate = false;
        self.state = State::Global;
    }

    fn start_item(&mut self, token: &str, context: &mut AnalysisContext) {
        if self.candidate {
            self.drop_item(context);
        }
        context.current_function.nloc -= 1;
        context.current_function.token_count -= 1;
        if context.current_function.name != "*global*" {
            context.current_function.end_line = self.prev_line;
            context.end_of_function();
        }
        self.attribute_item = token == "[<";
        self.arms = ArmTracker::new();
        if is_binding(token) && !self.items.in_container() {
            context.push_new_function("");
            self.candidate = true;
            self.has_params = false;
            self.lambda_heads = is_let_heading(token);
            self.state = if is_let_heading(token) {
                State::Name
            } else {
                State::Member
            };
        } else {
            context.current_function.nloc += 1;
            context.current_function.token_count += 1;
            self.state = State::Global;
        }
    }

    fn open_param(&mut self, context: &mut AnalysisContext) {
        self.has_params = true;
        if !context.current_function.full_parameters.is_empty() {
            context.parameter(",", None);
        }
    }

    fn adds_decision(&mut self, token: &str) -> bool {
        if token == "when" {
            return self.arms.in_pattern(self.depth);
        }
        self.arms.adds_decision(token, self.depth)
    }

    fn step_state(&mut self, token: &str, context: &mut AnalysisContext) {
        loop {
            match self.state.clone() {
                State::Global => return,
                State::Member => {
                    if token == "let" {
                        self.state = State::Name;
                        self.lambda_heads = true;
                    } else if token == "member" || is_modifier(token) {
                        // stay in Member
                    } else if token != "val" && is_fsharp_name(token) {
                        self.state = State::MemberDot(token.to_owned());
                    } else {
                        self.drop_item(context);
                    }
                    return;
                }
                State::MemberDot(self_name) => {
                    if token == "." {
                        self.state = State::Name;
                        return;
                    }
                    context.current_function.name.push_str(&self_name);
                    context.current_function.long_name.push_str(&self_name);
                    self.state = State::Params;
                    continue;
                }
                State::Name => {
                    if is_modifier(token) {
                        return;
                    }
                    if is_fsharp_name(token) {
                        context.current_function.name.push_str(token);
                        context.current_function.long_name.push_str(token);
                        self.state = State::Params;
                    } else {
                        self.drop_item(context);
                    }
                    return;
                }
                State::Params => {
                    if token == "<" && !self.has_params {
                        self.angles = 1;
                        self.state = State::Generics;
                    } else if token == "=" {
                        self.state = State::BodyStart;
                    } else if token == ":" {
                        self.state = State::Annotation;
                    } else if token == "," {
                        self.drop_item(context);
                    } else if token == "()" {
                        context.add_to_long_name(" ()");
                        self.has_params = true;
                    } else if token == "(" {
                        self.open_param(context);
                        context.add_to_long_name(" (");
                        self.state = State::BracketedParam;
                    } else {
                        self.open_param(context);
                        context.parameter(token, None);
                    }
                    return;
                }
                State::Generics => {
                    self.angles += angle_change(token);
                    if self.angles <= 0 {
                        self.angles = 0;
                        self.state = if token.ends_with('=') {
                            State::BodyStart
                        } else {
                            State::Params
                        };
                    }
                    return;
                }
                State::BracketedParam => {
                    self.angles += angle_change(token);
                    if self.depth == 0 {
                        context.add_to_long_name(" )");
                        self.angles = 0;
                        self.state = State::Params;
                    } else if token == "," && self.depth == 1 && self.angles <= 0 {
                        self.open_param(context);
                    } else if token == "," {
                        context.add_to_long_name(" ,");
                    } else {
                        context.parameter(token, None);
                    }
                    return;
                }
                State::Annotation => {
                    if token == "=" && self.depth == 0 {
                        self.state = State::BodyStart;
                    }
                    return;
                }
                State::BodyStart => {
                    self.candidate = false;
                    if !self.has_params
                        && !(self.lambda_heads && matches!(token, "fun" | "function"))
                    {
                        self.drop_item(context);
                    }
                    self.state = State::Global;
                    return;
                }
            }
        }
    }

    fn feed(&mut self, token: &str, line_start_col: Option<usize>, context: &mut AnalysisContext) {
        let starts = self.starts_item(token, line_start_col);
        if is_opener(token) {
            self.depth += 1;
        } else if is_closer(token) {
            self.depth = self.depth.saturating_sub(1);
            self.arms.close_to(self.depth);
        }
        if starts {
            self.start_item(token, context);
        } else {
            self.step_state(token, context);
        }
        if self.adds_decision(token) {
            context.add_condition(1);
        }
        self.last_token = Some(token.to_owned());
        self.prev_line = context.current_line;
    }

    fn finish(&mut self, context: &mut AnalysisContext) {
        if self.candidate {
            self.drop_item(context);
        }
        if context.current_function.name != "*global*" {
            context.end_of_function();
        }
    }
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut machine = FSharpMachine::new();
    let mut column = 0usize;
    let mut at_line_start = true;

    for token in tokens {
        if token.is_newline() {
            let _ = context.process_token_ref(&token);
            column = 0;
            at_line_start = true;
            continue;
        }
        if token.is_whitespace() {
            column += token.text.len();
            let _ = context.process_token_ref(&token);
            continue;
        }
        if token.is_comment() {
            if let Some(last_nl) = token.text.rfind('\n') {
                column = token.text.len() - last_nl - 1;
            } else {
                column += token.text.len();
            }
            let _ = context.process_token_ref(&token);
            continue;
        }

        let line_start_col = if at_line_start {
            at_line_start = false;
            Some(column)
        } else {
            None
        };
        if let Some(last_nl) = token.text.rfind('\n') {
            column = token.text.len() - last_nl - 1;
        } else {
            column += token.text.len();
        }

        let Some(processed) = context.process_token_ref(&token) else {
            continue;
        };
        machine.feed(processed.text.as_str(), line_start_col, context);
    }
    machine.finish(context);
    Ok(())
}
