use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::Token;

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["svelte"],
    language_names: &["svelte"],
    conditions: &["if", "for", "while", "catch", "&&", "||", "??", "case", "?"],
    tokenize: super::markup::tokenize_svelte,
    analyze,
};

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    super::markup::analyze(tokens, context, true)
}
