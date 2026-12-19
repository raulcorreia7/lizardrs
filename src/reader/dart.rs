use super::common::merge_suffixes;
use crate::reader::{clike, ReaderSpec};
use crate::token::{tokenize_c_like, Token};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["dart"],
    language_names: &["dart"],
    conditions: &["if", "for", "while", "catch", "on", "&&", "||", "case", "?", "??", "??="],
    tokenize,
    analyze: clike::analyze,
};

fn tokenize(source: &str) -> Vec<Token> {
    merge_suffixes(tokenize_c_like(source), &["?"])
}
