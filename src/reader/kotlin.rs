use super::common::merge_suffixes;
use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_with_options, Token, TokenizeOptions};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["kt", "kts"],
    language_names: &["kotlin"],
    conditions: &["if", "for", "while", "catch", "&&", "||", "?:"],
    tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

fn tokenize(source: &str) -> Vec<Token> {
    let tokens = merge_suffixes(
        tokenize_with_options(
            source,
            TokenizeOptions {
                nested_comments: true,
                triple_quotes: true,
                backtick_strings: true,
                cpp_raw_strings: true,
                ..TokenizeOptions::default()
            },
        ),
        &["!!", "?"],
    );
    let mut result = Vec::with_capacity(tokens.len());
    let mut iterator = tokens.into_iter().peekable();
    while let Some(token) = iterator.next() {
        if token.text == "?" && iterator.peek().is_some_and(|next| next.text == ":") {
            let mut elvis = token;
            elvis.text.push(':');
            result.push(elvis);
            iterator.next();
        } else {
            result.push(token);
        }
    }
    result
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    super::brace::analyze("fun", tokens, context)
}
