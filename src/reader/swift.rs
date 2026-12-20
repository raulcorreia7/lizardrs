use super::common::merge_suffixes;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_with_options, Token, TokenizeOptions};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["swift"],
    language_names: &["swift"],
    conditions: &["if", "for", "while", "catch", "guard", "&&", "||", "case", "?"],
    tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

fn tokenize(source: &str) -> Vec<Token> {
    let mut tokens = merge_suffixes(
        tokenize_with_options(
            source,
            TokenizeOptions {
                nested_comments: true,
                ..TokenizeOptions::default()
            },
        ),
        &["?", "!"],
    );
    for index in 0..tokens.len() {
        if tokens[index].text != "?" || tokens[index].space_before || index == 0 {
            continue;
        }
        let follows_closed_comment = tokens[index - 1].is_comment()
            && tokens[index - 1].text.ends_with("*/");
        if !follows_closed_comment {
            tokens[index].optional = true;
        }
    }
    tokens
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut crate::analysis::AnalysisContext,
) -> Result<(), String> {
    super::brace::analyze("func", tokens, context)
}
