use crate::domain::context::AnalysisContext;
use crate::domain::lang::ReaderSpec;
use crate::lex::{Token, TokenKind};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["cbl", "cob", "cobol"],
    language_names: &["cobol"],
    conditions: &[
        "IF", "ELSE IF", "ELSEIF", "UNTIL", "TIMES", "VARYING", "AT END", "AND", "OR", "WHEN",
    ],
    tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: true,
    analyze,
};

const PARAGRAPH_TOK: &str = "@COBOL_PARAGRAPH";
const SECTION_TOK: &str = "@COBOL_SECTION";

fn preprocess_fixed_format(source: &str) -> String {
    if source.is_empty() {
        return String::new();
    }
    let mut lines: Vec<String> = Vec::new();
    let bytes = source.as_bytes();
    let mut start = 0;
    let mut i = 0;
    while i <= bytes.len() {
        let is_end = i == bytes.len();
        let ending = if !is_end && bytes[i] == b'\r' && i + 1 < bytes.len() && bytes[i + 1] == b'\n'
        {
            "\r\n"
        } else if !is_end && bytes[i] == b'\n' {
            "\n"
        } else if !is_end && bytes[i] == b'\r' {
            "\r"
        } else if is_end {
            ""
        } else {
            i += 1;
            continue;
        };

        let raw_content = &source[start..i];
        let content: String = raw_content.chars().take(72).collect();
        let chars: Vec<char> = content.chars().collect();
        if chars.len() < 7 {
            lines.push(format!("{content}{ending}"));
        } else {
            let indicator = chars[6];
            let body: String = chars[7..].iter().collect();
            if matches!(indicator, '*' | '/' | 'D' | 'd') {
                lines.push(format!("*>{body}{ending}"));
            } else if indicator == '-' {
                let cont: String = if chars.len() > 11 {
                    chars[11..].iter().collect()
                } else {
                    body
                };
                if let Some(prev) = lines.last_mut() {
                    if prev.ends_with("\r\n") {
                        prev.truncate(prev.len() - 2);
                    } else if prev.ends_with('\n') || prev.ends_with('\r') {
                        prev.truncate(prev.len() - 1);
                    }
                }
                lines.push(format!("{cont}{ending}"));
            } else {
                lines.push(format!("{body}{ending}"));
            }
        }

        if is_end {
            break;
        }
        i += ending.len();
        start = i;
        if start == bytes.len() {
            break;
        }
    }
    lines.concat()
}

fn match_multiword(rest: &[u8], first: &[u8], second: &[u8]) -> Option<usize> {
    if rest.len() <= first.len() + second.len() || !rest[..first.len()].eq_ignore_ascii_case(first)
    {
        return None;
    }
    let mut k = first.len();
    if !rest[k].is_ascii_whitespace() {
        return None;
    }
    while k < rest.len() && rest[k].is_ascii_whitespace() {
        k += 1;
    }
    let end = k + second.len();
    if end <= rest.len()
        && rest[k..end].eq_ignore_ascii_case(second)
        && (end == rest.len()
            || !(rest[end].is_ascii_alphanumeric() || rest[end] == b'_' || rest[end] == b'-'))
    {
        Some(end)
    } else {
        None
    }
}

fn tokenize_raw(source: &str) -> Vec<Token> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut result = Vec::with_capacity(len / 4);
    let mut i = 0;

    while i < len {
        let b = bytes[i];

        // COBOL inline comment *> ...
        if b == b'*' && i + 1 < len && bytes[i + 1] == b'>' {
            let start = i;
            i += 2;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len && bytes[i + 1] == b'\n' {
                    i += 2;
                } else if bytes[i] == b'\n' {
                    break;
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

        // Multi-word COBOL keywords
        if b.is_ascii_alphabetic() {
            let rest = &bytes[i..];
            let multi = match_multiword(rest, b"ELSE", b"IF")
                .or_else(|| match_multiword(rest, b"WHEN", b"OTHER"))
                .or_else(|| match_multiword(rest, b"AT", b"END"))
                .or_else(|| match_multiword(rest, b"END", b"IF"))
                .or_else(|| match_multiword(rest, b"END", b"EVALUATE"))
                .or_else(|| match_multiword(rest, b"END", b"PERFORM"))
                .or_else(|| match_multiword(rest, b"END", b"SEARCH"));
            if let Some(mlen) = multi {
                result.push(Token::new(&source[i..i + mlen]));
                i += mlen;
                continue;
            }
        }

        // Hyphenated COBOL word [A-Za-z0-9]+(?:-[A-Za-z0-9]+)* or \w+
        if b.is_ascii_alphanumeric() || b == b'_' {
            let start = i;
            while i < len {
                if bytes[i].is_ascii_alphanumeric()
                    || bytes[i] == b'_'
                    || (bytes[i] == b'-' && i + 1 < len && bytes[i + 1].is_ascii_alphanumeric())
                {
                    i += 1;
                } else {
                    break;
                }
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

fn is_division_starter(token: &str) -> bool {
    token.eq_ignore_ascii_case("IDENTIFICATION")
        || token.eq_ignore_ascii_case("ENVIRONMENT")
        || token.eq_ignore_ascii_case("DATA")
        || token.eq_ignore_ascii_case("PROCEDURE")
        || token.eq_ignore_ascii_case("ID")
}

fn is_name_token(token: &Token) -> bool {
    !token.is_comment()
        && !token.text.is_empty()
        && token.text != "."
        && token.text.chars().next().is_some_and(char::is_alphanumeric)
}

fn emit_line(line: Vec<Token>, out: &mut Vec<Token>) {
    let mut leading = 0usize;
    let mut idx = 0usize;
    while idx < line.len() && line[idx].is_whitespace() {
        leading += line[idx].text.len();
        idx += 1;
    }
    let body: Vec<Token> = line
        .into_iter()
        .skip(idx)
        .filter(|t| !t.is_whitespace())
        .collect();
    if body.is_empty() {
        return;
    }
    if leading < 4 && is_name_token(&body[0]) {
        if body.len() >= 3 && body[1].text.eq_ignore_ascii_case("SECTION") && body[2].text == "." {
            out.push(Token::new(SECTION_TOK));
            let mut iter = body.into_iter();
            out.push(iter.next().unwrap());
            let _ = iter.next();
            let _ = iter.next();
            out.extend(iter);
            return;
        }
        if body.len() >= 2 && body[1].text == "." {
            let first = body[0].text.as_str();
            if !is_division_starter(first) && !first.eq_ignore_ascii_case("PROGRAM-ID") {
                out.push(Token::new(PARAGRAPH_TOK));
                let mut iter = body.into_iter();
                out.push(iter.next().unwrap());
                let _ = iter.next();
                out.extend(iter);
                return;
            }
        }
    }
    out.extend(body);
}

fn tokenize(source: &str) -> Vec<Token> {
    let fixed = preprocess_fixed_format(source);
    let raw = tokenize_raw(&fixed);
    let mut out = Vec::with_capacity(raw.len());
    let mut line = Vec::new();
    for token in raw {
        if token.is_newline() {
            emit_line(std::mem::take(&mut line), &mut out);
            out.push(token);
        } else {
            line.push(token);
        }
    }
    emit_line(line, &mut out);
    out
}

fn is_evaluate_statement_starter(token: &str) -> bool {
    const STARTERS: &[&str] = &[
        "MOVE",
        "ADD",
        "SUBTRACT",
        "MULTIPLY",
        "DIVIDE",
        "COMPUTE",
        "PERFORM",
        "IF",
        "ELSE",
        "EVALUATE",
        "SEARCH",
        "GO",
        "GOBACK",
        "EXIT",
        "STOP",
        "CALL",
        "READ",
        "WRITE",
        "REWRITE",
        "DELETE",
        "START",
        "OPEN",
        "CLOSE",
        "DISPLAY",
        "ACCEPT",
        "SET",
        "STRING",
        "UNSTRING",
        "INSPECT",
        "INITIALIZE",
        "CONTINUE",
        "NEXT",
        "RETURN",
        "RELEASE",
        "ENTRY",
        "ALTER",
        "MERGE",
        "SORT",
        "USE",
    ];
    STARTERS.iter().any(|s| token.eq_ignore_ascii_case(s))
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum State {
    Global,
    ParagraphName,
    SkipSectionName,
    ExpectDivision(String),
    AfterDivision(String),
}

struct CobolMachine {
    state: State,
    in_procedure: bool,
    in_function: bool,
    program_id: Option<String>,
    waiting_program_id: bool,
    in_evaluate: bool,
    after_evaluate_when: bool,
}

impl CobolMachine {
    fn new() -> Self {
        Self {
            state: State::Global,
            in_procedure: false,
            in_function: false,
            program_id: None,
            waiting_program_id: false,
            in_evaluate: false,
            after_evaluate_when: false,
        }
    }

    fn end_function(&mut self, context: &mut AnalysisContext) {
        if self.in_function {
            context.end_of_function();
            self.in_function = false;
        }
    }

    fn start_function(&mut self, name: &str, context: &mut AnalysisContext) {
        self.end_function(context);
        context.push_new_function(name);
        self.in_function = true;
    }

    fn ensure_preamble(&mut self, context: &mut AnalysisContext) {
        if !self.in_function && self.in_procedure {
            let name = self
                .program_id
                .clone()
                .unwrap_or_else(|| "(procedure)".to_owned());
            self.start_function(&name, context);
        }
    }

    fn clear_evaluate(&mut self) {
        self.in_evaluate = false;
        self.after_evaluate_when = false;
    }

    fn track_evaluate_when(&mut self, token: &str, context: &mut AnalysisContext) {
        if !self.in_procedure {
            return;
        }
        if token.eq_ignore_ascii_case("EVALUATE") {
            self.in_evaluate = true;
            self.after_evaluate_when = false;
            return;
        }
        if token.eq_ignore_ascii_case("END-EVALUATE") || token.eq_ignore_ascii_case("END EVALUATE")
        {
            self.clear_evaluate();
            return;
        }
        if !self.in_evaluate {
            return;
        }
        if token.eq_ignore_ascii_case("WHEN") {
            if self.after_evaluate_when {
                context.add_condition(-1);
            }
            self.after_evaluate_when = true;
            return;
        }
        if token.eq_ignore_ascii_case("WHEN OTHER") {
            self.after_evaluate_when = false;
            return;
        }
        if is_evaluate_statement_starter(token) {
            self.after_evaluate_when = false;
        }
    }

    fn apply_division(&mut self, division: &str, context: &mut AnalysisContext) {
        if division.eq_ignore_ascii_case("PROCEDURE") {
            self.end_function(context);
            self.in_procedure = true;
        } else {
            if self.in_procedure {
                self.end_function(context);
            }
            self.in_procedure = false;
        }
        self.clear_evaluate();
    }

    fn step(&mut self, token: &str, context: &mut AnalysisContext) {
        loop {
            match self.state.clone() {
                State::Global => {
                    if self.waiting_program_id {
                        if token != "." {
                            self.program_id = Some(token.to_owned());
                            self.waiting_program_id = false;
                        }
                        return;
                    }
                    if token == PARAGRAPH_TOK {
                        if self.in_procedure {
                            self.state = State::ParagraphName;
                        }
                        return;
                    }
                    if token == SECTION_TOK {
                        if self.in_procedure {
                            self.end_function(context);
                        }
                        self.state = State::SkipSectionName;
                        return;
                    }
                    if token.eq_ignore_ascii_case("PROGRAM-ID") {
                        self.waiting_program_id = true;
                        return;
                    }
                    if is_division_starter(token) {
                        self.state = State::ExpectDivision(token.to_owned());
                        return;
                    }
                    if self.in_procedure && token != "." {
                        self.ensure_preamble(context);
                    }
                    self.track_evaluate_when(token, context);
                    return;
                }
                State::ParagraphName => {
                    self.start_function(token, context);
                    self.state = State::Global;
                    return;
                }
                State::SkipSectionName => {
                    self.state = State::Global;
                    return;
                }
                State::ExpectDivision(div) => {
                    if token.eq_ignore_ascii_case("DIVISION") {
                        self.state = State::AfterDivision(div);
                        return;
                    }
                    self.state = State::Global;
                    if self.in_procedure {
                        self.start_function(&div, context);
                    }
                    return;
                }
                State::AfterDivision(div) => {
                    self.apply_division(&div, context);
                    self.state = State::Global;
                    if token == "." {
                        return;
                    }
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
    let mut machine = CobolMachine::new();
    for token in tokens {
        // Synthetic PARAGRAPH_TOK / SECTION_TOK are processed through `context` in Python's
        // preprocess -> token_counter -> state machine pipeline! Wait: Python emits them from
        // preprocess, so token_counter DOES count them (just like the original Python tokens).
        let Some(processed) = context.process_token_ref(&token) else {
            continue;
        };
        machine.step(processed.text.as_str(), context);
    }
    machine.end_function(context);
    Ok(())
}
