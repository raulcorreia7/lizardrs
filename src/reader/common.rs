use crate::token::Token;

pub fn is_code(token: &Token) -> bool {
    token.is_code()
}

pub fn code_token_count(tokens: &[Token]) -> usize {
    tokens.iter().filter(|token| is_code(token)).count()
}

pub fn next_code(tokens: &[Token], mut index: usize) -> Option<usize> {
    while index < tokens.len() {
        if is_code(&tokens[index]) {
            return Some(index);
        }
        index += 1;
    }
    None
}

pub fn previous_code(tokens: &[Token], mut index: usize) -> Option<usize> {
    while index > 0 {
        index -= 1;
        if is_code(&tokens[index]) {
            return Some(index);
        }
    }
    None
}

pub fn matching_delimiter(
    tokens: &[Token],
    open: usize,
    left: &str,
    right: &str,
) -> Option<usize> {
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate().skip(open) {
        if !is_code(token) {
            continue;
        }
        if token.text == left {
            depth += 1;
        } else if token.text == right {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return Some(index);
            }
        }
    }
    None
}

pub fn parameter_tokens(tokens: &[Token]) -> Vec<String> {
    tokens
        .iter()
        .filter(|token| is_code(token))
        .map(|token| token.text.clone())
        .collect()
}
