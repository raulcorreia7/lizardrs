pub mod buf;
pub mod clike;
pub mod js;
pub mod ruby;
pub mod ruby_buf;
pub mod scan;
pub mod script;
pub(crate) mod template;
pub mod token;
pub(crate) mod tsx;
pub mod types;

pub use crate::core::token_meta::{SoftKeyword, TokenKind};
pub use clike::{is_grouped_type_argument_token, match_wildcard_type_arguments};
pub use script::{tokenize_perl, tokenize_script};
pub use token::tokenize_with_options;
pub use types::{Token, TokenizeOptions};

pub fn tokenize_c_like(source: &str) -> Vec<Token> {
    tokenize_with_options(
        source,
        TokenizeOptions {
            cpp_raw_strings: true,
            wildcard_type_arguments: true,
            ..TokenizeOptions::default()
        },
    )
}

pub fn tokenize_c_family(source: &str) -> Vec<Token> {
    tokenize_with_options(
        source,
        TokenizeOptions {
            c_family: true,
            cpp_raw_strings: true,
            wildcard_type_arguments: true,
            ..TokenizeOptions::default()
        },
    )
}

pub fn tokenize_ruby(source: &str) -> Vec<Token> {
    let options = TokenizeOptions {
        c_comments: false,
        hash_comments: true,
        macros: false,
        backtick_strings: false,
        regex_literals: true,
        ruby_regex: true,
        ruby_interpolation: source.contains("#{"),
        ..TokenizeOptions::default()
    };
    let tokens = tokenize_with_options(source, options);
    ruby::finish_ruby_tokens(tokens)
}

pub fn tokenize_javascript(source: &str) -> Vec<Token> {
    let options = TokenizeOptions {
        regex_literals: true,
        plain_templates: !source.contains("${"),
        javascript_numbers: true,
        macros: false,
        wildcard_type_arguments: true,
        ..TokenizeOptions::default()
    };
    let tokens = if source.contains('`') && source.contains("${") {
        template::tokenize_javascript(source, options, tokenize_javascript)
    } else {
        tokenize_with_options(source, options)
    };
    js::finish_javascript_tokens(tokens)
}

pub fn tokenize_tsx(source: &str) -> Vec<Token> {
    let options = TokenizeOptions {
        regex_literals: true,
        backtick_strings: true,
        jsx_regex: true,
        javascript_numbers: true,
        macros: false,
        wildcard_type_arguments: true,
        ..TokenizeOptions::default()
    };
    let tokens = if source.contains('`') && source.contains("${") {
        template::tokenize_atomic(source, options, tokenize_tsx)
    } else {
        tokenize_with_options(source, options)
    };
    let tokens = tsx::tokenize_jsx(tokens, tokenize_tsx);
    js::finish_javascript_tokens(js::pack_tsx_type_arguments(tokens))
}
