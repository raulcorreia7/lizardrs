use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_with_options, Token, TokenizeOptions};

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
    tokenize_with_options(
        source,
        TokenizeOptions {
            macros: false,
            backtick_strings: true,
            ..TokenizeOptions::default()
        },
    )
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    super::brace::analyze("func", tokens, context)
}
