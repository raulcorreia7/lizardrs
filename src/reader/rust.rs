use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_rust, Token};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["rs"],
    language_names: &["rust"],
    conditions: &["if", "for", "while", "loop", "catch", "where", "&&", "||", "?"],
    tokenize: tokenize_rust,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    super::brace::analyze("fn", tokens, context)
}
