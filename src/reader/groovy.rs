mod lexer;
mod states;
mod statement;
mod tables;

use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::Token;

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["groovy", "gvy", "gy", "gsh", "gradle"],
    language_names: &["groovy"],
    conditions: &[
        "if", "for", "while", "catch", "&&", "||", "case", "?", "?:", "?=",
    ],
    tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

fn tokenize(source: &str) -> Vec<Token> {
    tables::preprocess(lexer::tokenize(source))
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut states = states::GroovyStates::new();
    let needs_implied = context
        .extensions
        .iter()
        .any(|extension| matches!(extension.name(), "nd" | "ns"));
    let mut statement_ends = needs_implied.then(statement::StatementEnds::new);
    for token in tokens {
        let line_boundary = context.newline || token.newline_count() > 0;
        if token.is_code() {
            if let Some(tracker) = statement_ends.as_mut() {
                let start_line = context.current_line;
                let end_line = start_line + token.newline_count();
                if tracker.ends_before(&token, start_line, end_line) {
                    context.record_implied_semicolon();
                }
            }
        }
        let processed = context.process_token(token.clone());
        if token.is_comment() || token.is_whitespace() || token.is_newline() {
            continue;
        }
        let Some(processed) = processed else {
            continue;
        };
        states.read_token(processed, context, line_boundary);
    }
    Ok(())
}
