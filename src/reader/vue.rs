use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::Token;

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["vue"],
    language_names: &["vue", "vuejs"],
    conditions: &["if", "for", "while", "catch", "&&", "||", "??", "case", "?"],
    tokenize: super::markup::tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    super::markup::analyze(tokens, context, false)
}
