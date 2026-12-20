use crate::analysis::AnalysisContext;
use crate::reader::{clike, ReaderSpec};
use crate::token::{tokenize_c_like, Token};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["ttcn", "ttcnpp"],
    language_names: &["ttcn", "ttcn3"],
    conditions: &[
        "if", "for", "while", "altstep", "alt", "interleave", "goto", "and", "or", "xor", "case",
    ],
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
    clike::analyze_keywords(&["function", "altstep"], tokens, context, clike::TTCN_PROFILE)
}
