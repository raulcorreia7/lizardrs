use crate::domain::context::AnalysisContext;
use crate::domain::lang::ReaderSpec;
use crate::lex::{Token, TokenKind};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["dart"],
    language_names: &["dart"],
    conditions: &[
        "if", "for", "while", "catch", "on", "&&", "||", "case", "?", "??", "??=",
    ],
    tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

fn tokenize(source: &str) -> Vec<Token> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut result = Vec::with_capacity(len / 4);
    let mut i = 0;

    while i < len {
        let b = bytes[i];

        // Block comment /* ... */
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = if i + 1 < len { i + 2 } else { len };
            result.push(Token::with_kind(&source[start..i], TokenKind::Comment));
            continue;
        }

        // Line comment // ...
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            let start = i;
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            result.push(Token::with_kind(&source[start..i], TokenKind::Comment));
            continue;
        }

        // Raw triple-quoted strings: r'''...''' or r"""..."""
        if b == b'r'
            && i + 3 < len
            && ((bytes[i + 1] == b'\'' && bytes[i + 2] == b'\'' && bytes[i + 3] == b'\'')
                || (bytes[i + 1] == b'"' && bytes[i + 2] == b'"' && bytes[i + 3] == b'"'))
        {
            let q = bytes[i + 1];
            let start = i;
            let mut j = i + 4;
            let mut closed = false;
            while j + 2 < len {
                if bytes[j] == q && bytes[j + 1] == q && bytes[j + 2] == q {
                    j += 3;
                    closed = true;
                    break;
                }
                j += 1;
            }
            if closed {
                result.push(Token::new(&source[start..j]));
                i = j;
                continue;
            }
        }

        // Regular triple-quoted strings: '''(?:\\.|(?!''')[^\\])*''' or """..."""
        if (b == b'\'' || b == b'"') && i + 2 < len && bytes[i + 1] == b && bytes[i + 2] == b {
            let q = b;
            let start = i;
            let mut j = i + 3;
            let mut closed = false;
            while j < len {
                if bytes[j] == b'\\' && j + 1 < len {
                    j += 2;
                } else if j + 2 < len && bytes[j] == q && bytes[j + 1] == q && bytes[j + 2] == q {
                    j += 3;
                    closed = true;
                    break;
                } else {
                    j += 1;
                }
            }
            if closed {
                result.push(Token::new(&source[start..j]));
                i = j;
                continue;
            }
        }

        // Raw single-line strings: r'[^'\r\n]*' or r"[^"\r\n]*" (backslash does NOT escape)
        if b == b'r' && i + 1 < len && (bytes[i + 1] == b'\'' || bytes[i + 1] == b'"') {
            let q = bytes[i + 1];
            let start = i;
            let mut j = i + 2;
            let mut closed = false;
            while j < len && bytes[j] != b'\r' && bytes[j] != b'\n' {
                if bytes[j] == q {
                    j += 1;
                    closed = true;
                    break;
                }
                j += 1;
            }
            if closed {
                result.push(Token::new(&source[start..j]));
                i = j;
                continue;
            }
        }

        // Regular single-line strings '...' or "..."
        if b == b'\'' || b == b'"' {
            let q = b;
            let start = i;
            let mut j = i + 1;
            let mut closed = false;
            while j < len {
                if bytes[j] == b'\\' && j + 1 < len {
                    j += 2;
                } else if bytes[j] == q {
                    j += 1;
                    closed = true;
                    break;
                } else {
                    j += 1;
                }
            }
            if closed {
                result.push(Token::new(&source[start..j]));
                i = j;
            } else {
                result.push(Token::new(&source[start..start + 1]));
                i = start + 1;
            }
            continue;
        }

        // Dart null-aware operators: ??=, ??, ?.., ?.
        if b == b'?' {
            if i + 2 < len && matches!(&bytes[i..i + 3], b"??=" | b"?..") {
                result.push(Token::new(&source[i..i + 3]));
                i += 3;
                continue;
            }
            if i + 1 < len && matches!(&bytes[i..i + 2], b"??" | b"?.") {
                result.push(Token::new(&source[i..i + 2]));
                i += 2;
                continue;
            }
        }

        // Preprocessor #...
        if b == b'#' {
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len && bytes[i + 1] == b'\n' {
                    i += 2;
                } else if bytes[i] == b'\n' {
                    break;
                } else {
                    i += 1;
                }
            }
            result.push(Token::with_kind(&source[start..i], TokenKind::Preprocessor));
            continue;
        }

        if b == b'\\' && i + 1 < len && bytes[i + 1] == b'\n' {
            result.push(Token::new(&source[i..i + 2]));
            i += 2;
            continue;
        }

        if b == b'\n' {
            result.push(Token::newline());
            i += 1;
            continue;
        }

        if b == b' ' || b == b'\t' || b == b'\r' {
            let start = i;
            while i < len && (bytes[i] == b' ' || bytes[i] == b'\t' || bytes[i] == b'\r') {
                i += 1;
            }
            result.push(Token::with_kind(&source[start..i], TokenKind::Whitespace));
            continue;
        }

        // Word \w+ optionally followed by nullable `?` when NOT followed by `.` (`\w+\?(?!\.)`)
        if b.is_ascii_alphanumeric() || b == b'_' {
            let start = i;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            if i < len && bytes[i] == b'?' && (i + 1 >= len || bytes[i + 1] != b'.') {
                i += 1;
            }
            result.push(Token::new(&source[start..i]));
            continue;
        }

        // Grouped wildcard/nullable generic type argument list `<...?>` (from token_pattern.py)
        if b == b'<'
            && let Some(end) = match_wildcard_generic(&source[i..])
        {
            result.push(Token::new(&source[i..i + end]));
            i += end;
            continue;
        }

        if let Some(sym_len) = match_combined_symbol(&bytes[i..]) {
            result.push(Token::new(&source[i..i + sym_len]));
            i += sym_len;
            continue;
        }

        let ch = source[i..].chars().next().expect("valid utf-8");
        let ch_len = ch.len_utf8();
        if ch.is_alphanumeric() {
            let start = i;
            i += ch_len;
            while i < len {
                let next = source[i..].chars().next().expect("valid utf-8");
                if next.is_alphanumeric() || next == '_' {
                    i += next.len_utf8();
                } else {
                    break;
                }
            }
            if i < len && bytes[i] == b'?' && (i + 1 >= len || bytes[i + 1] != b'.') {
                i += 1;
            }
            result.push(Token::new(&source[start..i]));
        } else if ch.is_whitespace() {
            result.push(Token::with_kind(
                &source[i..i + ch_len],
                TokenKind::Whitespace,
            ));
            i += ch_len;
        } else {
            result.push(Token::new(&source[i..i + ch_len]));
            i += ch_len;
        }
    }

    result
}

fn match_wildcard_generic(rest: &str) -> Option<usize> {
    let bytes = rest.as_bytes();
    if bytes.is_empty() || bytes[0] != b'<' {
        return None;
    }
    let mut depth = 0usize;
    let mut has_q = false;
    for (idx, &b) in bytes.iter().enumerate() {
        match b {
            b'<' => depth += 1,
            b'>' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return if has_q { Some(idx + 1) } else { None };
                }
            }
            b'?' => has_q = true,
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'_'
            | b' '
            | b'\t'
            | b'\r'
            | b'\n'
            | b'.'
            | b','
            | b'@'
            | b'['
            | b']' => {}
            _ => return None,
        }
    }
    None
}

fn match_combined_symbol(rest: &[u8]) -> Option<usize> {
    if rest.len() >= 3 {
        match &rest[..3] {
            b"<<=" | b">>=" | b"===" | b"!==" | b"..." => return Some(3),
            _ => {}
        }
    }
    if rest.len() >= 2 {
        match &rest[..2] {
            b":=" | b"::" | b"**" | b"||" | b"&&" | b"==" | b"!=" | b"<=" | b">=" | b"->"
            | b"=>" | b"++" | b"--" | b"+=" | b"-=" | b"^=" | b"&=" | b"|=" => return Some(2),
            _ => {}
        }
    }
    None
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NestState {
    Global,
    ClassName,
    ClassDec,
    ClassDecGenerics { depth: usize },
}

struct DartNesting {
    state: NestState,
    saved_name: String,
    bracket_level: usize,
}

impl DartNesting {
    fn new() -> Self {
        Self {
            state: NestState::Global,
            saved_name: String::new(),
            bracket_level: 0,
        }
    }

    fn step(&mut self, token: &str, context: &mut AnalysisContext) {
        match self.state {
            NestState::Global => {
                if token == "{" {
                    if self.bracket_level == 0 {
                        context.add_bare_nesting();
                    }
                } else if token == "}" {
                    if self.bracket_level == 0 {
                        context.pop_nesting();
                    }
                } else if token == "(" || token == "[" {
                    self.bracket_level += 1;
                } else if token == ")" || token == "]" {
                    self.bracket_level = self.bracket_level.saturating_sub(1);
                } else if self.bracket_level == 0
                    && matches!(
                        token,
                        "class" | "struct" | "namespace" | "union" | "mixin" | "enum"
                    )
                {
                    self.saved_name.clear();
                    self.state = NestState::ClassName;
                }
            }
            NestState::ClassName => {
                if token == "{" {
                    context.add_namespace(&self.saved_name);
                    self.state = NestState::Global;
                } else if token == ";" {
                    self.state = NestState::Global;
                } else if token
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_alphabetic() || c == '_')
                {
                    self.saved_name = token.to_owned();
                    self.state = NestState::ClassDec;
                } else {
                    self.state = NestState::Global;
                }
            }
            NestState::ClassDec => {
                if token == "{" {
                    context.add_namespace(&self.saved_name);
                    self.state = NestState::Global;
                } else if token == ";" {
                    self.state = NestState::Global;
                } else if token == "<" {
                    self.state = NestState::ClassDecGenerics { depth: 1 };
                }
            }
            NestState::ClassDecGenerics { mut depth } => {
                if token == "<" {
                    depth += 1;
                } else if token == ">" {
                    depth = depth.saturating_sub(1);
                }
                if depth == 0 {
                    self.state = NestState::ClassDec;
                } else {
                    self.state = NestState::ClassDecGenerics { depth };
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum State {
    Global,
    AccessorName(bool), // true = setter, false = getter
    Function,
    NamedConstructor,
    SkipGenerics {
        depth: usize,
    },
    Dec {
        paren_depth: usize,
    },
    DecGenerics {
        paren_depth: usize,
        angle_depth: usize,
    },
    DecToImp,
    InitList {
        depth: usize,
    },
    Imp {
        depth: usize,
    },
    ExpressionBody {
        depth: usize,
    },
}

struct SwitchFrame {
    brace: usize,
    paren: usize,
}

struct DartMachine {
    state: State,
    nesting: DartNesting,
    prev_token: Option<String>,
    suppress_next_catch: bool,
    switch_subject_paren: Option<usize>,
    switch_stack: Vec<SwitchFrame>,
}

impl DartMachine {
    fn new() -> Self {
        Self {
            state: State::Global,
            nesting: DartNesting::new(),
            prev_token: None,
            suppress_next_catch: false,
            switch_subject_paren: None,
            switch_stack: Vec::new(),
        }
    }

    fn current_type_name(context: &AnalysisContext) -> Option<String> {
        let prefix = context.with_namespace("");
        let trimmed = prefix.strip_suffix("::")?;
        trimmed.rsplit("::").next().map(str::to_owned)
    }

    fn unqualified_current_name(context: &AnalysisContext) -> &str {
        context
            .current_function
            .name
            .rsplit("::")
            .next()
            .unwrap_or(&context.current_function.name)
    }

    fn track_exceptions_and_switch(&mut self, token: &str, context: &mut AnalysisContext) {
        if token == "on" {
            self.suppress_next_catch = true;
        } else if token == "catch" && self.suppress_next_catch {
            context.add_condition(-1);
            self.suppress_next_catch = false;
        } else if token == "{" && self.suppress_next_catch {
            self.suppress_next_catch = false;
        }

        if let Some(paren) = self.switch_subject_paren.as_mut() {
            if token == "(" {
                *paren += 1;
            } else if token == ")" {
                *paren = paren.saturating_sub(1);
            } else if token == "{" && *paren == 0 {
                self.switch_stack.push(SwitchFrame { brace: 1, paren: 0 });
                self.switch_subject_paren = None;
            }
            return;
        }

        if token == "switch" && self.prev_token.as_deref() != Some(".") {
            self.switch_subject_paren = Some(0);
            return;
        }

        let Some(sw) = self.switch_stack.last_mut() else {
            return;
        };
        if token == "{" {
            sw.brace += 1;
        } else if token == "}" {
            sw.brace = sw.brace.saturating_sub(1);
            if sw.brace == 0 {
                self.switch_stack.pop();
            }
        } else if token == "(" || token == "[" {
            sw.paren += 1;
        } else if token == ")" || token == "]" {
            sw.paren = sw.paren.saturating_sub(1);
        } else if token == "=>"
            && sw.brace == 1
            && sw.paren == 0
            && self.prev_token.as_deref() != Some("_")
        {
            context.add_condition(1);
        }
    }

    fn enter_expression_body(&mut self, context: &mut AnalysisContext) {
        context.confirm_new_function();
        context.add_bare_nesting();
        self.state = State::ExpressionBody { depth: 0 };
    }

    fn end_expression_body(&mut self, context: &mut AnalysisContext) {
        context.pop_nesting();
        self.state = State::Global;
    }

    fn is_non_func_keyword(token: &str) -> bool {
        matches!(
            token,
            "if" | "else"
                | "for"
                | "while"
                | "do"
                | "switch"
                | "case"
                | "default"
                | "catch"
                | "try"
                | "finally"
                | "return"
                | "throw"
                | "rethrow"
                | "yield"
                | "await"
                | "assert"
                | "new"
                | "class"
                | "enum"
                | "mixin"
                | "extension"
                | "typedef"
                | "import"
                | "export"
                | "part"
                | "library"
                | "show"
                | "hide"
                | "as"
                | "is"
                | "in"
                | "on"
                | "extends"
                | "implements"
                | "with"
        )
    }

    fn try_new_func(&mut self, name: &str, context: &mut AnalysisContext) {
        context.try_new_function(name);
        self.state = State::Function;
    }

    fn step_dart(&mut self, token: &str, context: &mut AnalysisContext) {
        loop {
            match self.state.clone() {
                State::Global => {
                    if matches!(token, "factory" | "const") {
                        return;
                    }
                    if token == "get" {
                        self.state = State::AccessorName(false);
                        return;
                    }
                    if token == "set" {
                        self.state = State::AccessorName(true);
                        return;
                    }
                    if token == "operator" {
                        self.try_new_func("operator", context);
                        return;
                    }
                    if !Self::is_non_func_keyword(token)
                        && token
                            .chars()
                            .next()
                            .is_some_and(|c| c.is_alphabetic() || c == '_')
                        && !token.ends_with('?')
                    {
                        self.try_new_func(token, context);
                    }
                    return;
                }
                State::AccessorName(is_setter) => {
                    if token == "." || token == "(" {
                        let kind = if is_setter { "set" } else { "get" };
                        self.try_new_func(kind, context);
                        continue;
                    }
                    if token
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_alphabetic() || c == '_')
                    {
                        let name = if is_setter {
                            format!("{token}=")
                        } else {
                            token.to_owned()
                        };
                        context.try_new_function(&name);
                        self.state = if is_setter {
                            State::Function
                        } else {
                            State::DecToImp
                        };
                        return;
                    }
                    let kind = if is_setter { "set" } else { "get" };
                    self.try_new_func(kind, context);
                    continue;
                }
                State::Function => {
                    if token == "." {
                        if let Some(type_name) = Self::current_type_name(context)
                            && Self::unqualified_current_name(context) == type_name
                        {
                            self.state = State::NamedConstructor;
                            return;
                        }
                        self.state = State::Global;
                        return;
                    }
                    if token == "(" {
                        context.add_to_long_name("(");
                        self.state = State::Dec { paren_depth: 1 };
                        return;
                    }
                    if token == "<" {
                        self.state = State::SkipGenerics { depth: 1 };
                        return;
                    }
                    if context.current_function.name.ends_with("operator") {
                        context.current_function.name.push_str(token);
                        context.current_function.long_name.push_str(token);
                        return;
                    }
                    self.state = State::Global;
                    continue;
                }
                State::NamedConstructor => {
                    if token
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_alphabetic() || c == '_')
                    {
                        self.try_new_func(token, context);
                        return;
                    }
                    self.state = State::Global;
                    continue;
                }
                State::SkipGenerics { mut depth } => {
                    if token == "<" {
                        depth += 1;
                    } else if token == ">" {
                        depth = depth.saturating_sub(1);
                    }
                    self.state = if depth == 0 {
                        State::Function
                    } else {
                        State::SkipGenerics { depth }
                    };
                    return;
                }
                State::Dec { mut paren_depth } => {
                    if token == "<" {
                        context.add_to_long_name("<");
                        self.state = State::DecGenerics {
                            paren_depth,
                            angle_depth: 1,
                        };
                        return;
                    }
                    if token == "(" {
                        paren_depth += 1;
                        context.parameter(token, None);
                    } else if token == ")" {
                        paren_depth = paren_depth.saturating_sub(1);
                        if paren_depth == 0 {
                            context.add_to_long_name(")");
                            self.state = State::DecToImp;
                            return;
                        }
                        context.parameter(token, None);
                    } else {
                        context.parameter(token, None);
                    }
                    self.state = State::Dec { paren_depth };
                    return;
                }
                State::DecGenerics {
                    paren_depth,
                    mut angle_depth,
                } => {
                    context.add_to_long_name(token);
                    if token == "<" {
                        angle_depth += 1;
                    } else if token == ">" {
                        angle_depth = angle_depth.saturating_sub(1);
                    }
                    self.state = if angle_depth == 0 {
                        State::Dec { paren_depth }
                    } else {
                        State::DecGenerics {
                            paren_depth,
                            angle_depth,
                        }
                    };
                    return;
                }
                State::DecToImp => {
                    if matches!(token, "async" | "sync" | "*") {
                        return;
                    }
                    if token == "=>" {
                        self.enter_expression_body(context);
                        return;
                    }
                    if token == ":" {
                        self.state = State::InitList { depth: 0 };
                        return;
                    }
                    if token == "{" {
                        context.confirm_new_function();
                        self.state = State::Imp { depth: 1 };
                        return;
                    }
                    if token == ";" {
                        self.state = State::Global;
                        return;
                    }
                    self.state = State::Global;
                    continue;
                }
                State::InitList { mut depth } => {
                    if depth == 0 {
                        if token == "{" {
                            context.confirm_new_function();
                            self.state = State::Imp { depth: 1 };
                            return;
                        }
                        if token == "=>" {
                            self.enter_expression_body(context);
                            return;
                        }
                        if token == ";" {
                            self.state = State::Global;
                            return;
                        }
                    }
                    if matches!(token, "{" | "(" | "[") {
                        depth += 1;
                    } else if matches!(token, "}" | ")" | "]") {
                        depth = depth.saturating_sub(1);
                    }
                    self.state = State::InitList { depth };
                    return;
                }
                State::Imp { mut depth } => {
                    if token == "{" {
                        depth += 1;
                    } else if token == "}" {
                        depth = depth.saturating_sub(1);
                    }
                    self.state = if depth == 0 {
                        State::Global
                    } else {
                        State::Imp { depth }
                    };
                    return;
                }
                State::ExpressionBody { mut depth } => {
                    if matches!(token, "{" | "(" | "[") {
                        depth += 1;
                        self.state = State::ExpressionBody { depth };
                        return;
                    }
                    if matches!(token, "}" | ")" | "]") {
                        depth = depth.saturating_sub(1);
                        self.state = State::ExpressionBody { depth };
                        return;
                    }
                    if depth == 0 && token == ";" {
                        self.end_expression_body(context);
                        return;
                    }
                    return;
                }
            }
        }
    }

    fn feed(&mut self, token: &str, context: &mut AnalysisContext) {
        self.track_exceptions_and_switch(token, context);
        // DartStates runs BEFORE DartNestingStackStates in DartReader.parallel_states!
        self.step_dart(token, context);
        self.nesting.step(token, context);
        self.prev_token = Some(token.to_owned());
    }

    fn finish(&mut self, context: &mut AnalysisContext) {
        if matches!(self.state, State::ExpressionBody { .. }) {
            self.end_expression_body(context);
        }
    }
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut machine = DartMachine::new();
    for token in tokens {
        let Some(processed) = context.process_token_ref(&token) else {
            continue;
        };
        machine.feed(processed.text.as_str(), context);
    }
    machine.finish(context);
    Ok(())
}
