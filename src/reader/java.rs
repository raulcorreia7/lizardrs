use super::clike;
use crate::reader::ReaderSpec;
use crate::token::tokenize_c_like;

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["java"],
    language_names: &["java"],
    conditions: &["if", "for", "while", "catch", "&&", "||", "case", "?"],
    tokenize: tokenize_c_like,
    analyze: clike::analyze,
};
