use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_scala, Token};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["scala"],
    language_names: &["scala"],
    conditions: &["if", "for", "while", "catch", "do", "&&", "||", "case"],
    tokenize: tokenize_scala,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    super::brace::analyze("def", tokens, context)
}
