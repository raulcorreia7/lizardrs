use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::Token;

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["fs", "fsx"],
    language_names: &["fsharp"],
    conditions: &["if", "elif", "for", "while", "&&", "||"],
    tokenize: super::let_item::tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    super::let_item::analyze(tokens, context, false)
}
