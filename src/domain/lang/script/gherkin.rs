use crate::domain::context::AnalysisContext;
use crate::domain::lang::ReaderSpec;
use crate::lex::{Token, TokenKind};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["feature"],
    language_names: &["gherkin"],
    conditions: &[],
    tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum DocState {
    Normal,
    InDoc(&'static str),
}

struct GherkinMachine {
    doc: DocState,
    in_function: bool,
    in_outline: bool,
    held: Vec<Token>,
}

impl GherkinMachine {
    fn new() -> Self {
        Self {
            doc: DocState::Normal,
            in_function: false,
            in_outline: false,
            held: Vec::new(),
        }
    }

    fn feed(&mut self, token: Token, context: &mut AnalysisContext) {
        if token.is_newline() {
            if !self.held.is_empty() {
                self.held.push(token);
            } else {
                let _ = context.process_token(token);
            }
            return;
        }

        if let DocState::InDoc(delimiter) = self.doc {
            let stripped = token.text.trim_start();
            if stripped.starts_with(delimiter) {
                self.doc = DocState::Normal;
            }
            if !stripped.is_empty() {
                let _ = context.process_token(token);
            }
            return;
        }

        let stripped = token.text.trim_start();
        if stripped.is_empty() {
            return;
        }

        if stripped.starts_with('#') {
            let comment = Token::with_kind(stripped, TokenKind::Comment);
            if !self.held.is_empty() {
                self.held.push(comment);
            } else {
                let _ = context.process_token(comment);
            }
            return;
        }

        if self.in_function {
            if let Some(delim) = doc_delimiter(stripped) {
                self.doc = DocState::InDoc(delim);
                self.flush_for_content(context);
                let _ = context.process_token(token);
                return;
            }
        }

        if is_tag_line(stripped) {
            self.held.push(token);
            return;
        }

        if self.in_outline && is_examples_line(stripped) {
            self.emit_held(context);
            let _ = context.process_token(token);
            return;
        }

        if is_container_line(stripped) {
            self.finish_before_structure(context);
            let _ = context.process_token(token);
            return;
        }

        if let Some((is_outline, name)) = parse_declaration(stripped) {
            self.finish_before_structure(context);
            self.start_function(&name, context);
            self.in_outline = is_outline;
            let _ = context.process_token(token);
            return;
        }

        self.flush_for_content(context);
        let _ = context.process_token(token);
    }

    fn finish(&mut self, context: &mut AnalysisContext) {
        if !self.held.is_empty() {
            self.finish_before_structure(context);
        } else {
            self.end_function(context);
        }
    }

    fn flush_for_content(&mut self, context: &mut AnalysisContext) {
        if self.held.is_empty() {
            return;
        }
        if self.in_outline {
            self.emit_held(context);
        } else {
            self.finish_before_structure(context);
        }
    }

    fn finish_before_structure(&mut self, context: &mut AnalysisContext) {
        self.end_function(context);
        self.emit_held(context);
    }

    fn emit_held(&mut self, context: &mut AnalysisContext) {
        for held in self.held.drain(..) {
            let _ = context.process_token(held);
        }
    }

    fn start_function(&mut self, name: &str, context: &mut AnalysisContext) {
        context.push_new_function(name);
        context.current_function.nloc = 0;
        context.current_function.token_count = 0;
        self.in_function = true;
    }

    fn end_function(&mut self, context: &mut AnalysisContext) {
        if self.in_function {
            context.end_of_function();
            self.in_function = false;
            self.in_outline = false;
        }
        self.doc = DocState::Normal;
    }
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut machine = GherkinMachine::new();
    for token in tokens {
        machine.feed(token, context);
    }
    machine.finish(context);
    Ok(())
}

fn doc_delimiter(stripped: &str) -> Option<&'static str> {
    if stripped.starts_with("\"\"\"") {
        Some("\"\"\"")
    } else if stripped.starts_with("```") {
        Some("```")
    } else {
        None
    }
}

fn is_tag_line(stripped: &str) -> bool {
    let Some(rest) = stripped.strip_prefix('@') else {
        return false;
    };
    rest.chars().next().is_some_and(|c| !c.is_whitespace())
}

fn starts_with_keyword_colon(stripped: &str, keywords: &[&str]) -> bool {
    keywords.iter().any(|kw| {
        stripped
            .strip_prefix(kw)
            .is_some_and(|rest| rest.trim_start().starts_with(':'))
    })
}

fn is_container_line(stripped: &str) -> bool {
    starts_with_keyword_colon(stripped, &["Feature", "Rule"])
}

fn is_examples_line(stripped: &str) -> bool {
    starts_with_keyword_colon(stripped, &["Examples", "Scenarios"])
}

fn parse_declaration(stripped: &str) -> Option<(bool, String)> {
    const KINDS: &[(&str, bool)] = &[
        ("Background", false),
        ("Scenario Outline", true),
        ("Scenario Template", true),
        ("Scenario", false),
        ("Example", false),
    ];
    for &(kind, is_outline) in KINDS {
        let Some(rest) = stripped.strip_prefix(kind) else {
            continue;
        };
        let trimmed = rest.trim();
        if trimmed.is_empty() {
            return Some((is_outline, kind.to_owned()));
        }
        if let Some(after_colon) = trimmed.strip_prefix(':') {
            let title = after_colon.trim();
            let name = if title.is_empty() {
                kind.to_owned()
            } else {
                format!("{kind}: {title}")
            };
            return Some((is_outline, name));
        }
    }
    None
}

fn tokenize(source: &str) -> Vec<Token> {
    if source.is_empty() {
        return Vec::new();
    }
    let mut result = Vec::new();
    let bytes = source.as_bytes();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' || bytes[i] == b'\n' {
            if i > start {
                result.push(Token::new(&source[start..i]));
            }
            result.push(Token::newline());
            if bytes[i] == b'\r' && i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                i += 2;
            } else {
                i += 1;
            }
            start = i;
        } else {
            i += 1;
        }
    }
    if start < source.len() {
        result.push(Token::new(&source[start..]));
    }
    result
}
