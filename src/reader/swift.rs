use super::common::merge_suffixes;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_c_like, Token};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["swift"],
    language_names: &["swift"],
    conditions: &["if", "for", "while", "catch", "guard", "&&", "||", "case", "?"],
    tokenize,
    analyze,
};

fn tokenize(source: &str) -> Vec<Token> {
    merge_suffixes(tokenize_c_like(source), &["?", "!"])
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut crate::analysis::AnalysisContext,
) -> Result<(), String> {
    super::brace::analyze("func", tokens, context)
}
