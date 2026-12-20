use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_c_like, Token};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["zig"],
    language_names: &["zig"],
    conditions: &["if", "for", "while", "try", "catch", "and", "or", "orelse", "=>"],
    tokenize: tokenize_c_like,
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
