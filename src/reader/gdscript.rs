use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_script, Token};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["gd"],
    language_names: &["GDScript"],
    conditions: &[
        "if", "elif", "for", "while", "catch", "do", "&&", "||", "and", "or", "case", "?",
    ],
    tokenize: tokenize_script,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    super::python::analyze_keyword("func", tokens, context)
}
