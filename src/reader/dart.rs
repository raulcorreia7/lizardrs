use super::common::merge_suffixes;
use crate::analysis::AnalysisContext;
use crate::reader::{clike, ReaderSpec};
use crate::token::{tokenize_c_like, Token};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["dart"],
    language_names: &["dart"],
    conditions: &["if", "for", "while", "catch", "on", "&&", "||", "case", "?", "??", "??="],
    tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

pub fn analyze(
    filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    clike::analyze_with_profile(filename, tokens, context, clike::DART_PROFILE)
}

fn tokenize(source: &str) -> Vec<Token> {
    merge_suffixes(tokenize_c_like(source), &["?"])
}
