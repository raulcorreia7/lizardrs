use crate::domain::context::AnalysisContext;
use crate::domain::lang::ReaderSpec;
use crate::lex::Token;

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["svelte"],
    language_names: &["svelte"],
    conditions: &["if", "for", "while", "catch", "&&", "||", "??", "case", "?"],
    tokenize: super::markup::tokenize_svelte,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    super::javascript::analyze_svelte_stream(tokens, context)
}
