use crate::domain::context::AnalysisContext;
use crate::domain::lang::ReaderSpec;
use crate::lex::{Token, TokenKind};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["go"],
    language_names: &["go"],
    conditions: &["if", "for", "while", "catch", "&&", "||", "case", "?"],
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

        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            let start = i;
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            result.push(Token::with_kind(&source[start..i], TokenKind::Comment));
            continue;
        }

        if b == b'`' {
            let start = i;
            i += 1;
            while i < len && bytes[i] != b'`' {
                i += 1;
            }
            if i < len {
                i += 1;
            }
            result.push(Token::new(&source[start..i]));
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

        if b == b'"' || b == b'\'' {
            let quote = b;
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                } else if bytes[i] == quote {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            result.push(Token::new(&source[start..i]));
            continue;
        }

        if b.is_ascii_alphanumeric() || b == b'_' {
            let start = i;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            result.push(Token::new(&source[start..i]));
            continue;
        }

        if let Some(sym_len) = match_combined_symbol(&bytes[i..]) {
            result.push(Token::new(&source[i..i + sym_len]));
            i += sym_len;
            continue;
        }

        let ch = source[i..].chars().next().expect("nonempty utf-8");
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
            result.push(Token::new(&source[start..i]));
        } else if ch.is_whitespace() {
            result.push(Token::with_kind(&source[i..i + ch_len], TokenKind::Whitespace));
            i += ch_len;
        } else {
            result.push(Token::new(&source[i..i + ch_len]));
            i += ch_len;
        }
    }

    result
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

fn is_identifier(token: &str) -> bool {
    let mut chars = token.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_alphabetic() || first == '_') && chars.all(|c| c.is_alphanumeric() || c == '_')
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FuncKind {
    Declaration,
    Literal,
    Type,
}

struct SignatureScanner<'a> {
    tokens: &'a [Token],
    pos: usize,
    pending: Option<&'a str>,
    count: usize,
}

impl<'a> SignatureScanner<'a> {
    fn new(tokens: &'a [Token], start: usize) -> Self {
        Self {
            tokens,
            pos: start,
            pending: None,
            count: 0,
        }
    }

    fn peek(&mut self, skip_newlines: bool) -> &'a str {
        while self.pending.is_none() {
            if self.pos >= self.tokens.len() {
                self.pending = Some("");
                break;
            }
            let tok = &self.tokens[self.pos];
            self.pos += 1;
            if tok.is_comment() {
                if tok.text.contains('\n') {
                    if !skip_newlines {
                        self.pending = Some("\n");
                        break;
                    }
                }
                continue;
            }
            if tok.is_whitespace() {
                continue;
            }
            if tok.is_newline() {
                if skip_newlines {
                    continue;
                }
                self.pending = Some("\n");
                break;
            }
            self.pending = Some(tok.text.as_str());
        }
        if skip_newlines && self.pending == Some("\n") {
            self.pending = None;
            return self.peek(true);
        }
        self.pending.unwrap_or("")
    }

    fn take(&mut self, skip_newlines: bool) -> &'a str {
        let tok = self.peek(skip_newlines);
        self.pending = None;
        if !tok.is_empty() && tok != "\n" {
            self.count += 1;
        }
        tok
    }

    fn balanced(&mut self) {
        let open = self.take(true);
        let Some(close) = closing_bracket(open) else {
            return;
        };
        let mut stack = vec![close];
        while self.pos < self.tokens.len() {
            let tok = &self.tokens[self.pos];
            self.pos += 1;
            if tok.is_whitespace() || tok.is_newline() || tok.is_comment() {
                continue;
            }
            self.count += 1;
            let text = tok.text.as_str();
            if let Some(c) = closing_bracket(text) {
                stack.push(c);
            } else if stack.last() == Some(&text) {
                stack.pop();
                if stack.is_empty() {
                    return;
                }
            }
        }
    }

    fn read_type(&mut self, skip_newlines: bool) {
        let token = self.peek(skip_newlines);
        match token {
            "*" | "**" | "<" | "chan" => {
                self.take(skip_newlines);
                if self.peek(true) == "<" {
                    self.take(true);
                }
                if self.peek(true) == "-" {
                    self.take(true);
                }
                self.read_type(true);
            }
            "(" | "[" => {
                self.balanced();
                if token == "[" {
                    self.read_type(false);
                }
            }
            "map" => {
                self.take(skip_newlines);
                if self.peek(false) == "[" {
                    self.balanced();
                    self.read_type(false);
                }
            }
            "struct" | "interface" => {
                self.take(skip_newlines);
                if self.peek(true) == "{" {
                    self.balanced();
                }
            }
            "func" => {
                self.take(skip_newlines);
                if self.peek(true) == "(" {
                    self.balanced();
                    self.read_type(false);
                }
            }
            other
                if is_identifier(other)
                    && !matches!(
                        other,
                        "const" | "var" | "type" | "return" | "if" | "for" | "switch"
                    ) =>
            {
                self.take(skip_newlines);
                if self.peek(false) == "." {
                    self.take(false);
                    self.take(false);
                }
                if self.peek(false) == "[" {
                    self.balanced();
                }
            }
            _ => {}
        }
    }
}

fn closing_bracket(tok: &str) -> Option<&'static str> {
    match tok {
        "(" => Some(")"),
        "[" => Some("]"),
        "{" => Some("}"),
        _ => None,
    }
}

fn starts_declaration(tokens: &[Token], after_func: usize) -> bool {
    let mut i = after_func;
    while i < tokens.len() && (tokens[i].is_whitespace() || tokens[i].is_newline()) {
        i += 1;
    }
    if i >= tokens.len() {
        return false;
    }
    let tok = tokens[i].text.as_str();
    is_identifier(tok) && tok != "func"
}

fn scan_func_signature(tokens: &[Token], after_func: usize) -> (FuncKind, usize, usize) {
    if starts_declaration(tokens, after_func) {
        return (FuncKind::Declaration, 0, 0);
    }
    let mut scanner = SignatureScanner::new(tokens, after_func);
    let first = scanner.peek(true);
    if first != "(" {
        let kind = if is_identifier(first) && first != "func" {
            FuncKind::Declaration
        } else {
            FuncKind::Type
        };
        return (kind, 0, 0);
    }
    scanner.balanced();
    let parameters = scanner.count;
    scanner.read_type(false);
    let following = scanner.peek(false);
    if following == "(" {
        return (FuncKind::Declaration, 0, 0);
    }
    let kind = if following == "{" {
        FuncKind::Literal
    } else {
        FuncKind::Type
    };
    (kind, scanner.count, parameters)
}

fn scan_var_declaration(tokens: &[Token], after_var: usize) -> (String, usize) {
    let mut scanner = SignatureScanner::new(tokens, after_var);
    let name = scanner.peek(false);
    if !is_identifier(name) {
        return (String::new(), 0);
    }
    let owned_name = name.to_owned();
    scanner.take(false);
    scanner.read_type(false);
    if scanner.peek(false) == "=" {
        scanner.take(false);
        return (owned_name, scanner.count);
    }
    (String::new(), scanner.count)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum State {
    Global,
    TypeDef,
    AfterTypeName,
    SkipBraces { depth: usize, return_to_impl: bool },
    FuncName,
    ExpectFuncDec,
    SkipTypeParams { open: &'static str, close: &'static str, depth: usize },
    MemberFunc { depth: usize },
    FuncDec { depth: usize },
    ExpectFuncImpl,
    FuncType { remaining: usize },
    LiteralSignature { remaining: usize, params: usize },
    VarDeclaration { name: String, remaining: usize },
    VarInitializer { name: String },
}

struct Frame {
    state: State,
    is_function: bool,
    last_token: String,
}

impl Frame {
    fn new(is_function: bool) -> Self {
        Self {
            state: State::Global,
            is_function,
            last_token: String::new(),
        }
    }
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut stack = vec![Frame::new(false)];
    let mut anon_count = 0usize;

    for idx in 0..tokens.len() {
        let Some(processed) = context.process_token_ref(&tokens[idx]) else {
            continue;
        };
        let text = processed.text.as_str();
        step(&mut stack, text, &tokens, idx, &mut anon_count, context);
        if let Some(frame) = stack.last_mut() {
            frame.last_token.clear();
            frame.last_token.push_str(text);
        }
    }
    Ok(())
}

fn start_func(
    stack: &mut [Frame],
    tokens: &[Token],
    idx: usize,
    explicit_name: &str,
    anon_count: &mut usize,
    context: &mut AnalysisContext,
) {
    let (kind, count, parameters) = scan_func_signature(tokens, idx + 1);
    let last_token = stack
        .last()
        .map(|f| f.last_token.as_str())
        .unwrap_or("");
    let is_type = kind == FuncKind::Type
        || (kind == FuncKind::Literal && matches!(last_token, "]" | "chan" | "*"));
    if is_type {
        if count > 0 {
            stack.last_mut().expect("frame").state = State::FuncType { remaining: count };
        }
    } else if kind == FuncKind::Literal {
        let name = if explicit_name.is_empty() {
            let n = format!("anonymous__{}", *anon_count);
            *anon_count += 1;
            n
        } else {
            explicit_name.to_owned()
        };
        context.push_new_function(&name);
        stack.last_mut().expect("frame").state = if count == 0 {
            State::ExpectFuncImpl
        } else {
            State::LiteralSignature {
                remaining: count,
                params: parameters,
            }
        };
    } else {
        context.push_new_function("");
        stack.last_mut().expect("frame").state = State::FuncName;
    }
}

fn step(
    stack: &mut Vec<Frame>,
    token: &str,
    tokens: &[Token],
    idx: usize,
    anon_count: &mut usize,
    context: &mut AnalysisContext,
) {
    loop {
        let state = stack
            .last()
            .map(|frame| frame.state.clone())
            .unwrap_or(State::Global);
        match state {
            State::Global => {
                match token {
                    "func" => {
                        start_func(stack, tokens, idx, "", anon_count, context);
                    }
                    "type" => {
                        if stack.last().is_some_and(|f| f.last_token != "(") {
                            stack.last_mut().expect("frame").state = State::TypeDef;
                        }
                    }
                    "var" => {
                        let (name, count) = scan_var_declaration(tokens, idx + 1);
                        if count > 0 {
                            stack.last_mut().expect("frame").state = State::VarDeclaration {
                                name,
                                remaining: count,
                            };
                        }
                    }
                    "{" => {
                        stack.push(Frame::new(false));
                    }
                    "}" => {
                        if stack.len() > 1 {
                            let popped = stack.pop().expect("frame");
                            if popped.is_function {
                                context.end_of_function();
                                if let Some(parent) = stack.last_mut() {
                                    parent.state = State::Global;
                                }
                            }
                        }
                    }
                    _ => {}
                }
                return;
            }
            State::FuncType { remaining } => {
                let next = remaining.saturating_sub(1);
                stack.last_mut().expect("frame").state = if next == 0 {
                    State::Global
                } else {
                    State::FuncType { remaining: next }
                };
                return;
            }
            State::LiteralSignature { remaining, params } => {
                let next_params = if params > 0 {
                    if token != "(" && token != ")" {
                        context.parameter(token, None);
                    }
                    params - 1
                } else {
                    0
                };
                let next_rem = remaining.saturating_sub(1);
                stack.last_mut().expect("frame").state = if next_rem == 0 {
                    State::ExpectFuncImpl
                } else {
                    State::LiteralSignature {
                        remaining: next_rem,
                        params: next_params,
                    }
                };
                return;
            }
            State::VarDeclaration { name, remaining } => {
                let next_rem = remaining.saturating_sub(1);
                stack.last_mut().expect("frame").state = if next_rem == 0 {
                    if !name.is_empty() {
                        State::VarInitializer { name }
                    } else {
                        State::Global
                    }
                } else {
                    State::VarDeclaration {
                        name,
                        remaining: next_rem,
                    }
                };
                return;
            }
            State::VarInitializer { name } => {
                stack.last_mut().expect("frame").state = State::Global;
                if token == "func" {
                    start_func(stack, tokens, idx, &name, anon_count, context);
                    return;
                }
                continue;
            }
            State::TypeDef => {
                stack.last_mut().expect("frame").state = State::AfterTypeName;
                return;
            }
            State::AfterTypeName => {
                stack.last_mut().expect("frame").state = match token {
                    "struct" | "interface" => State::SkipBraces {
                        depth: 0,
                        return_to_impl: false,
                    },
                    _ => State::Global,
                };
                return;
            }
            State::SkipBraces {
                mut depth,
                return_to_impl,
            } => {
                if token == "{" {
                    depth += 1;
                } else if token == "}" {
                    depth = depth.saturating_sub(1);
                }
                stack.last_mut().expect("frame").state = if depth == 0 {
                    if return_to_impl {
                        State::ExpectFuncImpl
                    } else {
                        State::Global
                    }
                } else {
                    State::SkipBraces {
                        depth,
                        return_to_impl,
                    }
                };
                return;
            }
            State::FuncName => {
                if token == "`" {
                    return;
                }
                if token == "(" {
                    let nested = context
                        .stacked_functions
                        .last()
                        .is_some_and(|f| f.name != "*global*");
                    stack.last_mut().expect("frame").state = if nested {
                        State::FuncDec { depth: 0 }
                    } else {
                        State::MemberFunc { depth: 0 }
                    };
                    continue;
                }
                if token == "{" {
                    stack.last_mut().expect("frame").state = State::ExpectFuncImpl;
                    continue;
                }
                context.current_function.name.push_str(token);
                context.current_function.long_name.push_str(token);
                stack.last_mut().expect("frame").state = State::ExpectFuncDec;
                return;
            }
            State::ExpectFuncDec => {
                if token == "(" {
                    stack.last_mut().expect("frame").state = State::FuncDec { depth: 0 };
                    continue;
                }
                if token == "<" || token == "[" {
                    let (open, close) = if token == "<" { ("<", ">") } else { ("[", "]") };
                    stack.last_mut().expect("frame").state = State::SkipTypeParams {
                        open,
                        close,
                        depth: 0,
                    };
                    continue;
                }
                stack.last_mut().expect("frame").state = State::Global;
                return;
            }
            State::SkipTypeParams {
                open,
                close,
                mut depth,
            } => {
                if token == open {
                    depth += 1;
                } else if token == close {
                    depth = depth.saturating_sub(1);
                }
                stack.last_mut().expect("frame").state = if depth == 0 {
                    State::ExpectFuncDec
                } else {
                    State::SkipTypeParams { open, close, depth }
                };
                return;
            }
            State::MemberFunc { mut depth } => {
                if token == "(" {
                    depth += 1;
                } else if token == ")" {
                    depth = depth.saturating_sub(1);
                }
                context.add_to_long_name(token);
                stack.last_mut().expect("frame").state = if depth == 0 {
                    State::FuncName
                } else {
                    State::MemberFunc { depth }
                };
                return;
            }
            State::FuncDec { mut depth } => {
                if token == "(" {
                    depth += 1;
                } else if token == ")" {
                    depth = depth.saturating_sub(1);
                } else {
                    context.parameter(token, None);
                }
                stack.last_mut().expect("frame").state = if depth == 0 {
                    State::ExpectFuncImpl
                } else {
                    State::FuncDec { depth }
                };
                return;
            }
            State::ExpectFuncImpl => {
                if token == "{" {
                    let last = stack
                        .last()
                        .map(|f| f.last_token.as_str())
                        .unwrap_or("");
                    if last == "struct" || last == "interface" {
                        stack.last_mut().expect("frame").state = State::SkipBraces {
                            depth: 0,
                            return_to_impl: true,
                        };
                        continue;
                    }
                    stack.push(Frame::new(true));
                }
                return;
            }
        }
    }
}
