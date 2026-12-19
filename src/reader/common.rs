use crate::token::Token;

pub fn is_code(token: &Token) -> bool {
    token.is_code()
}

pub fn code_token_count(tokens: &[Token]) -> usize {
    tokens.iter().filter(|token| is_code(token)).count()
}

pub fn next_code(tokens: &[Token], mut index: usize) -> Option<usize> {
    while index < tokens.len() {
        if is_code(&tokens[index]) && !tokens[index].text.trim().is_empty() {
            return Some(index);
        }
        index += 1;
    }
    None
}

pub fn previous_code(tokens: &[Token], mut index: usize) -> Option<usize> {
    while index > 0 {
        index -= 1;
        if is_code(&tokens[index]) && !tokens[index].text.trim().is_empty() {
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

pub fn merge_suffixes(tokens: Vec<Token>, suffixes: &[&str]) -> Vec<Token> {
    let mut result = Vec::with_capacity(tokens.len());
    let mut index = 0;
    while index < tokens.len() {
        let mut token = tokens[index].clone();
        let is_word = !token.text.is_empty()
            && token
                .text
                .chars()
                .all(|character| character.is_alphanumeric() || character == '_' || character == '$');
        if is_word {
            for suffix in suffixes {
                let bytes = suffix.as_bytes();
                if index + bytes.len() < tokens.len()
                    && bytes.iter().enumerate().all(|(offset, byte)| {
                        tokens[index + offset + 1].text.as_bytes() == [*byte]
                    })
                {
                    token.text.push_str(suffix);
                    index += bytes.len();
                    break;
                }
            }
        }
        result.push(token);
        index += 1;
    }
    result
}
