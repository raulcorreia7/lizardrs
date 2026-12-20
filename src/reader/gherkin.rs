use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_c_like, Token, TokenKind};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["feature"],
    language_names: &["gherkin"],
    conditions: &[],
    tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut in_function = false;

    for token in tokens {
        if token.is_newline() {
            let _ = context.process_token(token);
            continue;
        }
        let stripped = token.text.trim_start();
        if stripped.is_empty() {
            continue;
        }
        if let Some((_kind, name)) = declaration(stripped) {
            if in_function {
                context.pop_nesting();
                in_function = false;
            }
            context.start_function(&name);
            context.current_function.nloc = 0;
            context.current_function.token_count = 0;
            in_function = true;
            let _ = context.process_token(token);
            continue;
        }
        if is_container(stripped) && in_function {
            context.pop_nesting();
            in_function = false;
        }
        let _ = context.process_token(token);
    }
    if in_function {
        context.pop_nesting();
    }
    Ok(())
}

fn declaration(line: &str) -> Option<(&'static str, String)> {
    for kind in [
        "Scenario Outline",
        "Scenario Template",
        "Background",
        "Scenario",
        "Example",
    ] {
        let Some(rest) = line.strip_prefix(kind) else {
            continue;
        };
        if !rest.is_empty()
            && !rest.starts_with(':')
            && !rest.chars().next().is_some_and(char::is_whitespace)
        {
            continue;
        }
        let title = rest.trim().strip_prefix(':').unwrap_or(rest.trim()).trim();
        let name = if title.is_empty() {
            kind.to_owned()
        } else {
            format!("{kind}: {title}")
        };
        return Some((kind, name));
    }
    None
}

fn is_container(line: &str) -> bool {
    line.starts_with("Feature:") || line.starts_with("Rule:")
}

fn tokenize(source: &str) -> Vec<Token> {
    let mut result = Vec::new();
    for raw in source.split_inclusive('\n') {
        let (content, ending) = if let Some(content) = raw.strip_suffix("\r\n") {
            (content, "\r\n")
        } else if let Some(content) = raw.strip_suffix('\n') {
            (content, "\n")
        } else if let Some(content) = raw.strip_suffix('\r') {
            (content, "\r")
        } else {
            (raw, "")
        };
        if !content.is_empty() {
            let mut token = Token::new(content);
            if content.trim_start().starts_with('#') {
                token.kind = TokenKind::Comment;
            }
            result.push(token);
        }
        if !ending.is_empty() {
            result.extend(tokenize_c_like(ending));
        }
    }
    result
}
