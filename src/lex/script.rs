use crate::lex::token::tokenize_with_options;
use crate::lex::types::{Token, TokenizeOptions};

pub fn tokenize_script(source: &str) -> Vec<Token> {
    let options = TokenizeOptions {
        c_comments: false,
        hash_comments: true,
        macros: false,
        triple_quotes: true,
        backtick_strings: false,
        ..TokenizeOptions::default()
    };
    let mut tokens = tokenize_with_options(source, options);
    let mut in_docstring_prefix = false;
    for token in &mut tokens {
        if token.is_code() && (token.text.starts_with("\"\"\"") || token.text.starts_with("'''")) {
            in_docstring_prefix = true;
        } else if in_docstring_prefix && token.is_newline() {
            in_docstring_prefix = false;
        }
    }
    tokens
}

pub fn tokenize_perl(source: &str) -> Vec<Token> {
    let tokens = tokenize_with_options(
        source,
        TokenizeOptions {
            c_comments: false,
            hash_comments: true,
            macros: false,
            ..TokenizeOptions::default()
        },
    );
    let mut result = Vec::with_capacity(tokens.len());
    for token in tokens {
        if token.is_code() && token.text.starts_with('$') && token.text.len() > 1 {
            let mut sigil = Token::new("$");
            sigil.space_before = token.space_before;
            let mut name = Token::new(&token.text[1..]);
            name.space_before = false;
            result.push(sigil);
            result.push(name);
        } else {
            result.push(token);
        }
    }
    let mut previous = None;
    for token in &mut result {
        if !token.is_code() {
            continue;
        }
        if previous
            .as_deref()
            .is_some_and(|previous| matches!(previous, "->" | "::"))
            && perl_member_name(&token.text)
        {
            token.member_name = true;
        }
        previous = Some(token.text.clone());
    }
    result
}

fn perl_member_name(text: &str) -> bool {
    matches!(
        text,
        "if" | "elsif"
            | "unless"
            | "while"
            | "until"
            | "for"
            | "foreach"
            | "when"
            | "given"
            | "default"
            | "do"
            | "&&"
            | "||"
            | "and"
            | "or"
            | "?"
            | ":"
            | "else"
            | "catch"
            | "switch"
            | "case"
    )
}
