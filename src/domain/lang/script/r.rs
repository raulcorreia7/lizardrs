use crate::domain::context::AnalysisContext;
use crate::domain::lang::ReaderSpec;
use crate::lex::{Token, TokenKind};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["r", "R"],
    language_names: &["r", "R"],
    conditions: &[
        "if", "else if", "for", "while", "repeat", "switch", "tryCatch", "try", "ifelse", "&&",
        "||", "&", "|",
    ],
    tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

/// Matches R raw string literal: `[rR](["'])(-*)(?:\(.*?\)|\[.*?\]|\{.*?\}|\|.*?\|)\2\1`.
fn match_r_raw_string(bytes: &[u8], start: usize) -> Option<usize> {
    let len = bytes.len();
    if start + 3 >= len || !matches!(bytes[start], b'r' | b'R') {
        return None;
    }
    let quote = bytes[start + 1];
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let mut k = start + 2;
    while k < len && bytes[k] == b'-' {
        k += 1;
    }
    let dash_count = k - (start + 2);
    if k >= len {
        return None;
    }
    let close_delim = match bytes[k] {
        b'(' => b')',
        b'[' => b']',
        b'{' => b'}',
        b'|' => b'|',
        _ => return None,
    };
    let mut i = k + 1;
    while i < len {
        if bytes[i] == close_delim {
            let mut m = i + 1;
            let mut d = 0;
            while m < len && bytes[m] == b'-' && d < dash_count {
                m += 1;
                d += 1;
            }
            if d == dash_count && m < len && bytes[m] == quote {
                return Some(m + 1);
            }
        }
        i += 1;
    }
    None
}

fn tokenize(source: &str) -> Vec<Token> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut result = Vec::with_capacity(len / 4);
    let mut i = 0;

    while i < len {
        let b = bytes[i];

        // R comment: #[^\n]*
        if b == b'#' {
            let start = i;
            i += 1;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            result.push(Token::with_kind(&source[start..i], TokenKind::Comment));
            continue;
        }

        // R raw string r"(...)", R"---[...]---", etc.
        if b == b'r' || b == b'R' {
            if let Some(end) = match_r_raw_string(bytes, i) {
                result.push(Token::new(&source[i..end]));
                i = end;
                continue;
            }
        }

        // Backtick-quoted identifier `...`
        if b == b'`' {
            let start = i;
            let mut j = i + 1;
            let mut closed = false;
            while j < len {
                if bytes[j] == b'\\' && j + 1 < len {
                    j += 2;
                } else if bytes[j] == b'`' {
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
                result.push(Token::new("`"));
                i += 1;
            }
            continue;
        }

        // R infix operator %[a-zA-Z_*/>]+%
        if b == b'%' && i + 2 < len {
            let mut j = i + 1;
            while j < len
                && (bytes[j].is_ascii_alphabetic()
                    || matches!(bytes[j], b'_' | b'*' | b'/' | b'>'))
            {
                j += 1;
            }
            if j > i + 1 && j < len && bytes[j] == b'%' {
                result.push(Token::new(&source[i..j + 1]));
                i = j + 1;
                continue;
            }
        }

        // R-specific multi-char operators: <-, ->, ..., :::, ::
        if i + 2 < len && matches!(&bytes[i..i + 3], b"..." | b":::") {
            result.push(Token::new(&source[i..i + 3]));
            i += 3;
            continue;
        }
        if i + 1 < len && matches!(&bytes[i..i + 2], b"<-" | b"->" | b"::") {
            result.push(Token::new(&source[i..i + 2]));
            i += 2;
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

        // Python's RReader overrides preprocess() without stripping horizontal whitespace,
        // so whitespace runs pass through token_counter/line_counter as tokens while RStates skips them.
        if b == b' ' || b == b'\t' || b == b'\r' {
            let start = i;
            while i < len && (bytes[i] == b' ' || bytes[i] == b'\t' || bytes[i] == b'\r') {
                i += 1;
            }
            result.push(Token::new(&source[start..i]));
            continue;
        }

        if b == b'"' || b == b'\'' {
            let quote = b;
            let start = i;
            let mut j = i + 1;
            let mut closed = false;
            while j < len {
                if bytes[j] == b'\\' && j + 1 < len {
                    j += 2;
                } else if bytes[j] == quote {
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
            result.push(Token::new(&source[start..i]));
        } else if ch.is_whitespace() {
            result.push(Token::new(&source[i..i + ch_len]));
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

const MAX_RECENT: usize = 10;

fn is_r_identifier_token(token: &str) -> bool {
    if token == "." {
        return true;
    }
    if token.is_empty() {
        return false;
    }
    token
        .chars()
        .all(|c| c.is_alphanumeric() || c == '_' || c == '.')
}

fn has_left_assignment(recent: &[String]) -> bool {
    recent.len() >= 2 && matches!(recent[recent.len() - 2].as_str(), "<-" | "=")
}

fn extract_left_assignment_names(recent: &[String]) -> Vec<String> {
    if recent.len() < 3 {
        return vec!["(anonymous)".to_owned()];
    }
    let assignment_index = recent.len() - 2;
    let mut function_names: Vec<String> = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    let mut i = assignment_index as isize - 1;

    while i >= 0 {
        let tok = recent[i as usize].as_str();
        if matches!(tok, "<-" | "=") {
            if !current.is_empty() {
                current.reverse();
                function_names.push(current.concat());
                current.clear();
            }
            i -= 1;
            continue;
        }
        if matches!(tok, "function" | "\\" | "(" | ")" | "{" | "}" | "\n") {
            break;
        }
        if is_r_identifier_token(tok) {
            current.push(tok);
            i -= 1;
        } else {
            break;
        }
    }
    if !current.is_empty() {
        current.reverse();
        function_names.push(current.concat());
    }
    if function_names.is_empty() {
        vec!["(anonymous)".to_owned()]
    } else {
        function_names.reverse();
        function_names
    }
}

fn extract_formal_name(tokens: &[String]) -> String {
    let mut head: Vec<&str> = Vec::new();
    for tok in tokens {
        if tok == "=" {
            break;
        }
        head.push(tok.as_str());
    }
    if head.is_empty() {
        return String::new();
    }
    if head.len() == 1 && head[0].len() >= 2 && head[0].starts_with('`') && head[0].ends_with('`')
    {
        return head[0][1..head[0].len() - 1].to_owned();
    }
    head.concat()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Global,
    FunctionParams,
    ReadParams,
    FunctionBody,
    CheckRightAssignment,
    ReadRightAssignmentName,
}

struct RMachine {
    state: State,
    recent_tokens: Vec<String>,
    brace_count: isize,
    in_braced_function: bool,
    additional_function_names: Vec<String>,
    parameter_depth: usize,
    parameter_tokens: Vec<String>,
}

impl RMachine {
    fn new() -> Self {
        Self {
            state: State::Global,
            recent_tokens: Vec::with_capacity(MAX_RECENT + 1),
            brace_count: 0,
            in_braced_function: false,
            additional_function_names: Vec::new(),
            parameter_depth: 0,
            parameter_tokens: Vec::new(),
        }
    }

    fn record_recent(&mut self, token: &str) {
        if !token.chars().all(char::is_whitespace) && token != "\n" {
            self.recent_tokens.push(token.to_owned());
            if self.recent_tokens.len() > MAX_RECENT {
                self.recent_tokens.remove(0);
            }
        }
    }

    fn start_declaration(
        &mut self,
        allow_anonymous: bool,
        close_enclosing: bool,
        context: &mut AnalysisContext,
    ) -> bool {
        let names = if has_left_assignment(&self.recent_tokens) {
            extract_left_assignment_names(&self.recent_tokens)
        } else if allow_anonymous {
            vec!["(anonymous)".to_owned()]
        } else {
            return false;
        };
        if close_enclosing {
            context.end_of_function();
            self.brace_count = 0;
            self.in_braced_function = false;
        }
        context.push_new_function(&names[0]);
        self.additional_function_names = names.into_iter().skip(1).collect();
        self.state = State::FunctionParams;
        true
    }

    fn finish_parameter(&mut self, context: &mut AnalysisContext) {
        if !self.parameter_tokens.is_empty() {
            let declaration = self.parameter_tokens.join(" ");
            let name = extract_formal_name(&self.parameter_tokens);
            context.parameter(&declaration, Some(&name));
            self.parameter_tokens.clear();
        }
    }

    fn end_current_function(&mut self) {
        self.state = State::CheckRightAssignment;
        self.brace_count = 0;
        self.in_braced_function = false;
    }

    fn finalize_with_multiple(&mut self, context: &mut AnalysisContext) {
        let primary = context.current_function.clone();
        context.end_of_function();
        for extra_name in self.additional_function_names.drain(..) {
            context.push_new_function(&extra_name);
            context.current_function.cyclomatic_complexity = primary.cyclomatic_complexity;
            context.current_function.start_line = primary.start_line;
            context.current_function.end_line = primary.end_line;
            context.end_of_function();
        }
    }

    fn step(&mut self, token: &str, context: &mut AnalysisContext) {
        if token.chars().all(char::is_whitespace) {
            return;
        }
        loop {
            match self.state {
                State::Global => {
                    self.record_recent(token);
                    if token == "function" || token == "\\" {
                        self.start_declaration(true, false, context);
                    }
                    return;
                }
                State::FunctionParams => {
                    if token == "(" {
                        context.add_to_long_name("(");
                        self.parameter_depth = 0;
                        self.parameter_tokens.clear();
                        self.state = State::ReadParams;
                        return;
                    }
                    self.state = State::FunctionBody;
                    continue;
                }
                State::ReadParams => {
                    if token == ")" && self.parameter_depth == 0 {
                        self.finish_parameter(context);
                        context.add_to_long_name(")");
                        self.state = State::FunctionBody;
                    } else if token == "," && self.parameter_depth == 0 {
                        self.finish_parameter(context);
                    } else {
                        self.parameter_tokens.push(token.to_owned());
                        if matches!(token, "(" | "[" | "{") {
                            self.parameter_depth += 1;
                        } else if matches!(token, ")" | "]" | "}") {
                            self.parameter_depth = self.parameter_depth.saturating_sub(1);
                        }
                    }
                    return;
                }
                State::FunctionBody => {
                    self.record_recent(token);
                    if token == "{" {
                        if self.brace_count == 0 {
                            self.in_braced_function = true;
                        }
                        self.brace_count += 1;
                        return;
                    }
                    if token == "}" {
                        self.brace_count -= 1;
                        if self.brace_count == 0 && self.in_braced_function {
                            self.end_current_function();
                        }
                        return;
                    }
                    if token == "function" || token == "\\" {
                        let _ = self.start_declaration(false, true, context);
                    }
                    return;
                }
                State::CheckRightAssignment => {
                    if token == "->" {
                        self.state = State::ReadRightAssignmentName;
                        return;
                    }
                    self.finalize_with_multiple(context);
                    self.state = State::Global;
                    continue;
                }
                State::ReadRightAssignmentName => {
                    if is_r_identifier_token(token) {
                        context.current_function.name = token.to_owned();
                        self.finalize_with_multiple(context);
                        self.state = State::Global;
                        return;
                    }
                    self.finalize_with_multiple(context);
                    self.state = State::Global;
                    continue;
                }
            }
        }
    }

    fn finish(&mut self, context: &mut AnalysisContext) {
        if matches!(
            self.state,
            State::FunctionBody | State::CheckRightAssignment | State::ReadRightAssignmentName
        ) && context.current_function.name != "*global*"
        {
            self.finalize_with_multiple(context);
        }
    }
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut machine = RMachine::new();
    for token in tokens {
        let is_nl = token.is_newline();
        let processed = context.process_token_ref(&token);
        if is_nl {
            if machine.state == State::FunctionBody && !machine.in_braced_function {
                machine.end_current_function();
            }
            continue;
        }
        let Some(processed) = processed else {
            continue;
        };
        machine.step(processed.text.as_str(), context);
    }
    machine.finish(context);
    Ok(())
}
