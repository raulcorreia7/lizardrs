use crate::domain::lang::let_item::{fold_into_enclosing_function, ArmTracker};
use crate::domain::context::AnalysisContext;
use crate::domain::lang::ReaderSpec;
use crate::lex::{Token, TokenKind};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["ml"],
    language_names: &["ocaml"],
    conditions: &["if", "for", "while", "when", "&&", "||"],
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

        // Nested OCaml block comment (* ... *)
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
            result.push(Token::with_kind(&source[start..i], TokenKind::Comment));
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

        // Quoted string literal "..."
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
            result.push(Token::new(&source[start..i]));
            continue;
        }

        // OCaml quoted string {id|...|id}
        if b == b'{' {
            if let Some(end) = match_ocaml_quoted_string(bytes, i) {
                result.push(Token::new(&source[i..end]));
                i = end;
                continue;
            }
        }

        // Character literal 'a', '\n', '\x41', '\065' vs type variable 'a
        if b == b'\'' {
            if let Some(end) = match_ocaml_char(bytes, i) {
                result.push(Token::new(&source[i..end]));
                i = end;
                continue;
            }
            result.push(Token::new("'"));
            i += 1;
            continue;
        }

        // Unit `()` and empty list `[]` literals
        if i + 1 < len && matches!(&bytes[i..i + 2], b"()" | b"[]") {
            result.push(Token::new(&source[i..i + 2]));
            i += 2;
            continue;
        }

        // Multi-char OCaml punctuation/operators (note Pygments OCaml splits `<=`/`>=`)
        if i + 1 < len {
            match &bytes[i..i + 2] {
                b";;" | b"[|" | b"|]" | b"->" | b"&&" | b"||" | b"::" | b":=" | b".." | b"|>"
                | b"@@" | b":>" => {
                    result.push(Token::new(&source[i..i + 2]));
                    i += 2;
                    continue;
                }
                _ => {}
            }
        }

        // Identifier / keyword / constructor (may include trailing `'`)
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            i += 1;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'\'')
            {
                i += 1;
            }
            result.push(Token::new(&source[start..i]));
            continue;
        }

        // Number literal
        if b.is_ascii_digit() {
            let start = i;
            i += 1;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'.')
            {
                if bytes[i] == b'.' && i + 1 < len && bytes[i + 1] == b'.' {
                    break;
                }
                i += 1;
            }
            result.push(Token::new(&source[start..i]));
            continue;
        }

        let ch = source[i..].chars().next().expect("valid utf-8");
        let ch_len = ch.len_utf8();
        result.push(Token::new(&source[i..i + ch_len]));
        i += ch_len;
    }

    result
}

fn match_ocaml_char(bytes: &[u8], start: usize) -> Option<usize> {
    let len = bytes.len();
    if start + 2 >= len || bytes[start] != b'\'' {
        return None;
    }
    if bytes[start + 1] == b'\\' {
        let mut j = start + 2;
        if j >= len {
            return None;
        }
        if bytes[j].is_ascii_digit() {
            while j < len && bytes[j].is_ascii_digit() && j < start + 5 {
                j += 1;
            }
        } else if bytes[j] == b'x' {
            j += 1;
            while j < len && bytes[j].is_ascii_hexdigit() && j < start + 5 {
                j += 1;
            }
        } else {
            j += 1;
        }
        if j < len && bytes[j] == b'\'' {
            return Some(j + 1);
        }
        return None;
    }
    if bytes[start + 1] != b'\'' && bytes[start + 1] != b'\n' && bytes[start + 2] == b'\'' {
        return Some(start + 3);
    }
    None
}

fn match_ocaml_quoted_string(bytes: &[u8], start: usize) -> Option<usize> {
    let len = bytes.len();
    if start + 2 >= len || bytes[start] != b'{' {
        return None;
    }
    let mut k = start + 1;
    while k < len && (bytes[k].is_ascii_lowercase() || bytes[k] == b'_') {
        k += 1;
    }
    if k >= len || bytes[k] != b'|' {
        return None;
    }
    let tag = &bytes[start + 1..k];
    let mut i = k + 1;
    while i < len {
        if bytes[i] == b'|'
            && i + 1 + tag.len() < len
            && &bytes[i + 1..i + 1 + tag.len()] == tag
            && bytes[i + 1 + tag.len()] == b'}'
        {
            return Some(i + 2 + tag.len());
        }
        i += 1;
    }
    None
}

fn is_opener(token: &str) -> bool {
    matches!(
        token,
        "(" | "[" | "{" | "[|" | "begin" | "struct" | "sig" | "object"
    )
}

fn is_closer(token: &str) -> bool {
    matches!(token, ")" | "]" | "}" | "|]" | "end")
}

fn is_other_item(token: &str) -> bool {
    matches!(
        token,
        "type" | "module" | "open" | "include" | "exception" | "external"
    )
}

fn is_non_ending_keyword(token: &str) -> bool {
    matches!(
        token,
        "and"
            | "as"
            | "assert"
            | "begin"
            | "class"
            | "constraint"
            | "do"
            | "downto"
            | "else"
            | "exception"
            | "external"
            | "for"
            | "fun"
            | "function"
            | "functor"
            | "if"
            | "in"
            | "include"
            | "inherit"
            | "initializer"
            | "land"
            | "lazy"
            | "let"
            | "lor"
            | "lsl"
            | "lsr"
            | "lxor"
            | "asr"
            | "match"
            | "method"
            | "mod"
            | "module"
            | "mutable"
            | "new"
            | "nonrec"
            | "object"
            | "of"
            | "open"
            | "or"
            | "private"
            | "rec"
            | "sig"
            | "struct"
            | "then"
            | "to"
            | "try"
            | "type"
            | "val"
            | "virtual"
            | "when"
            | "while"
            | "with"
    )
}

fn is_name_or_literal(token: &str) -> bool {
    let Some(first) = token.chars().next() else {
        return false;
    };
    (first.is_alphanumeric() || matches!(first, '_' | '\'' | '"' | '`'))
        && !is_non_ending_keyword(token)
}

fn ends_expression(token: &str) -> bool {
    is_closer(token) || matches!(token, "done" | "()") || is_name_or_literal(token)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Global,
    Name,
    Params,
    BracketedParam { param_depth: usize },
    Annotation,
    BodyStart,
}

struct OCamlMachine {
    state: State,
    depth: usize,
    prev_line: i64,
    last_token: Option<String>,
    has_params: bool,
    continues_param: bool,
    after_label: bool,
    arms: ArmTracker,
    structs: Vec<usize>,
    local_lets: Vec<usize>,
    item_kind: Option<String>,
}

impl OCamlMachine {
    fn new() -> Self {
        Self {
            state: State::Global,
            depth: 0,
            prev_line: 0,
            last_token: None,
            has_params: false,
            continues_param: false,
            after_label: false,
            arms: ArmTracker::new(),
            structs: Vec::new(),
            local_lets: Vec::new(),
            item_kind: None,
        }
    }

    fn item_depth(&self) -> usize {
        self.structs.last().copied().unwrap_or(0)
    }

    fn in_heading_position(&self) -> bool {
        self.depth == self.item_depth()
            && match self.last_token.as_deref() {
                None | Some(";;") | Some("struct") => true,
                Some(prev) => ends_expression(prev),
            }
    }

    fn end_function(&self, end_line: Option<i64>, context: &mut AnalysisContext) {
        if context.current_function.name != "*global*" {
            if let Some(line) = end_line {
                if line > 0 {
                    context.current_function.end_line = line;
                }
            }
            context.end_of_function();
        }
    }

    fn end_item(&mut self, token: &str, was_newline: bool, context: &mut AnalysisContext) -> i64 {
        let line = i64::from(was_newline);
        context.current_function.nloc -= line;
        context.current_function.token_count -= 1;
        self.end_function(Some(self.prev_line), context);
        self.arms = ArmTracker::new();
        self.local_lets.clear();
        self.item_kind = Some(if token == "and" {
            "let".to_owned()
        } else {
            token.to_owned()
        });
        line
    }

    fn start_other_item(&mut self, token: &str, was_newline: bool, context: &mut AnalysisContext) {
        let line = self.end_item(token, was_newline, context);
        context.current_function.nloc += line;
        context.current_function.token_count += 1;
    }

    fn start_item(&mut self, token: &str, was_newline: bool, context: &mut AnalysisContext) {
        self.end_item(token, was_newline, context);
        context.push_new_function("");
        self.has_params = false;
        self.continues_param = false;
        self.after_label = false;
        self.state = State::Name;
    }

    fn open(&mut self, token: &str) {
        if token == "struct"
            && self.item_kind.as_deref() == Some("module")
            && self.depth == self.item_depth()
        {
            self.structs.push(self.depth + 1);
            self.item_kind = None;
        }
        self.depth += 1;
    }

    fn close(&mut self, context: &mut AnalysisContext) {
        self.depth = self.depth.saturating_sub(1);
        self.arms.close_to(self.depth);
        while self.local_lets.last().is_some_and(|&d| d > self.depth) {
            self.local_lets.pop();
        }
        if self.structs.last().is_some_and(|&d| d > self.depth) {
            self.structs.pop();
            self.item_kind = Some("module".to_owned());
            self.arms = ArmTracker::new();
            self.end_function(None, context);
        }
    }

    fn add_param_token(&mut self, token: &str, context: &mut AnalysisContext) {
        if self.has_params && !self.continues_param {
            context.parameter(",", None);
        }
        context.parameter(token, None);
        self.has_params = true;
    }

    fn step(&mut self, token: &str, was_newline: bool, context: &mut AnalysisContext) {
        loop {
            match self.state {
                State::Global => {
                    if is_opener(token) {
                        self.open(token);
                    } else if is_closer(token) {
                        self.close(context);
                    } else if token == ";;" && self.depth == self.item_depth() {
                        self.start_other_item(token, was_newline, context);
                    } else if is_other_item(token) && self.in_heading_position() {
                        self.start_other_item(token, was_newline, context);
                    } else if token == "let" && self.in_heading_position() {
                        self.start_item(token, was_newline, context);
                    } else if token == "let" {
                        self.local_lets.push(self.depth);
                    } else if token == "in" && !self.local_lets.is_empty() {
                        self.local_lets.pop();
                    } else if token == "and"
                        && self.item_kind.as_deref() == Some("let")
                        && self.depth == self.item_depth()
                        && !self.local_lets.contains(&self.depth)
                    {
                        self.start_item(token, was_newline, context);
                    } else if self.arms.adds_decision(token, self.depth) {
                        context.add_condition(1);
                    }
                    return;
                }
                State::Name => {
                    if token == "rec" {
                        return;
                    }
                    if is_name_or_literal(token) {
                        context.current_function.name.push_str(token);
                        context.current_function.long_name.push_str(token);
                        self.state = State::Params;
                        return;
                    }
                    fold_into_enclosing_function(context);
                    self.state = State::Global;
                    continue;
                }
                State::Params => {
                    if token == "=" {
                        self.state = State::BodyStart;
                        return;
                    }
                    if token == ":" && self.after_label {
                        context.parameter(token, None);
                        self.continues_param = true;
                        self.after_label = false;
                        return;
                    }
                    if token == ":" {
                        self.state = State::Annotation;
                        return;
                    }
                    self.add_param_token(token, context);
                    self.after_label =
                        matches!(self.last_token.as_deref(), Some("~") | Some("?"))
                            && token != "(";
                    self.continues_param = matches!(token, "~" | "?");
                    if token == "(" {
                        self.state = State::BracketedParam { param_depth: 1 };
                    }
                    return;
                }
                State::BracketedParam { mut param_depth } => {
                    context.parameter(token, None);
                    if is_opener(token) {
                        param_depth += 1;
                    } else if is_closer(token) {
                        param_depth = param_depth.saturating_sub(1);
                        if param_depth == 0 {
                            self.continues_param = false;
                            self.state = State::Params;
                            return;
                        }
                    }
                    self.state = State::BracketedParam { param_depth };
                    return;
                }
                State::Annotation => {
                    if token == "=" {
                        self.state = State::BodyStart;
                    }
                    return;
                }
                State::BodyStart => {
                    if !self.has_params && !matches!(token, "fun" | "function") {
                        fold_into_enclosing_function(context);
                    }
                    self.state = State::Global;
                    continue;
                }
            }
        }
    }
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut machine = OCamlMachine::new();
    for token in tokens {
        let was_newline = context.newline;
        let Some(processed) = context.process_token_ref(&token) else {
            continue;
        };
        let text = processed.text.as_str();
        machine.step(text, was_newline, context);
        machine.last_token = Some(text.to_owned());
        machine.prev_line = context.current_line;
    }
    machine.end_function(None, context);
    Ok(())
}
