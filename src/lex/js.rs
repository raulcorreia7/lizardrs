use crate::lex::types::{Token, is_identifier_continue, is_identifier_start, previous_code_index};

pub(crate) fn pack_tsx_type_arguments(tokens: Vec<Token>) -> Vec<Token> {
    let mut result = Vec::with_capacity(tokens.len());
    let mut index = 0;
    while index < tokens.len() {
        if tokens[index].text == "<"
            && let Some((end, text)) = packed_tsx_type_argument(&tokens, index)
            && tsx_type_argument_allowed(&result)
        {
            let mut packed = Token::new(text);
            packed.space_before = tokens[index].space_before;
            result.push(packed);
            index = end + 1;
            continue;
        }
        result.push(tokens[index].clone());
        index += 1;
    }
    result
}

fn packed_tsx_type_argument(tokens: &[Token], start: usize) -> Option<(usize, String)> {
    let mut cursor = start + 1;
    let mut text = "<".to_owned();
    let mut expect_name = true;
    loop {
        let token = tokens.get(cursor)?;
        if token.space_before || token.is_whitespace() || token.is_comment() {
            return None;
        }
        if token.text == ">" && !expect_name {
            text.push('>');
            return packed_type_argument_text(&text).then_some((cursor, text));
        }
        if expect_name {
            if matches!(token.text.as_str(), "." | ">") {
                return None;
            }
            text.push_str(&token.text);
            expect_name = false;
        } else if token.text == "." {
            text.push('.');
            expect_name = true;
        } else {
            return None;
        }
        cursor += 1;
    }
}

fn tsx_type_argument_allowed(tokens: &[Token]) -> bool {
    let Some(previous) = tokens
        .iter()
        .rev()
        .find(|token| token.is_code() && !token.text.trim().is_empty())
    else {
        return false;
    };
    !matches!(
        previous.text.as_str(),
        "(" | "["
            | "{"
            | "}"
            | ">"
            | ","
            | "="
            | "=>"
            | "return"
            | "?"
            | ":"
            | "&&"
            | "||"
            | "??"
            | "!"
            | "yield"
            | "default"
            | "case"
            | ";"
    )
}

fn packed_type_argument_text(text: &str) -> bool {
    let Some(inner) = text
        .strip_prefix('<')
        .and_then(|text| text.strip_suffix('>'))
    else {
        return false;
    };
    !inner.is_empty()
        && inner.split('.').all(|segment| {
            let mut characters = segment.chars();
            characters
                .next()
                .is_some_and(|character| character.is_ascii_alphabetic())
                && characters.all(|character| character.is_ascii_alphanumeric())
        })
}

pub(crate) fn finish_javascript_tokens(tokens: Vec<Token>) -> Vec<Token> {
    let mut tokens = combine_javascript_optional_names(split_nullish_assignments(tokens));
    mark_spaced_javascript_optional_tokens(&mut tokens);
    tokens
}

pub(crate) fn javascript_number_end(source: &str) -> usize {
    let bytes = source.as_bytes();
    for (prefix, radix) in [
        ("0x", 16),
        ("0X", 16),
        ("0b", 2),
        ("0B", 2),
        ("0o", 8),
        ("0O", 8),
    ] {
        if source.starts_with(prefix) {
            let mut index = prefix.len();
            while index < bytes.len() {
                let character = bytes[index] as char;
                let valid = match radix {
                    16 => character.is_ascii_hexdigit() || character == '_',
                    8 => matches!(character, '0'..='7' | '_'),
                    _ => matches!(character, '0' | '1' | '_'),
                };
                if !valid {
                    break;
                }
                index += 1;
            }
            if index > prefix.len() {
                if bytes.get(index) == Some(&b'n') {
                    index += 1;
                }
                return index;
            }
        }
    }

    let mut index = 0_usize;
    while index < bytes.len() && (bytes[index].is_ascii_digit() || bytes[index] == b'_') {
        index += 1;
    }
    if index < bytes.len() && matches!(bytes[index], b'e' | b'E') {
        let exponent = index;
        index += 1;
        if index < bytes.len() && matches!(bytes[index], b'+' | b'-') {
            index += 1;
        }
        let digits = index;
        while index < bytes.len() && (bytes[index].is_ascii_digit() || bytes[index] == b'_') {
            index += 1;
        }
        if index == digits {
            index = exponent;
        }
    }
    if bytes.get(index) == Some(&b'n') {
        index += 1;
    }
    index
}

fn split_nullish_assignments(tokens: Vec<Token>) -> Vec<Token> {
    let mut result = Vec::with_capacity(tokens.len());
    for token in tokens {
        if token.is_code() && token.text == "??=" {
            let mut nullish = Token::new("??");
            nullish.space_before = token.space_before;
            result.push(nullish);
            result.push(Token::new("="));
        } else {
            result.push(token);
        }
    }
    result
}

fn combine_javascript_optional_names(tokens: Vec<Token>) -> Vec<Token> {
    let capacity = tokens.len();
    let mut tokens = tokens.into_iter().peekable();
    let mut result: Vec<Token> = Vec::with_capacity(capacity);
    while let Some(token) = tokens.next() {
        let adjacent_name = token.text == "?" && !token.space_before && !result.is_empty() && {
            let previous = result.last_mut().expect("nonempty result");
            let name = !previous.text.is_empty()
                && previous
                    .text
                    .chars()
                    .all(|character| character.is_alphanumeric() || character == '_');
            name || previous.text.starts_with('"') || previous.text.starts_with('\'')
        };
        if adjacent_name {
            let mut pending = Vec::new();
            while tokens
                .peek()
                .is_some_and(|next| next.is_whitespace() || next.is_newline())
            {
                pending.push(tokens.next().expect("peeked token"));
            }
            if tokens
                .peek()
                .is_none_or(|next| matches!(next.text.as_str(), ":" | "," | ")"))
            {
                result.last_mut().expect("nonempty result").text.push('?');
                result.append(&mut pending);
                continue;
            }
            result.push(token);
            result.append(&mut pending);
            continue;
        }
        result.push(token);
    }
    result
}

fn mark_spaced_javascript_optional_tokens(tokens: &mut [Token]) {
    for index in 0..tokens.len() {
        if tokens[index].text != "?" || !tokens[index].is_code() {
            continue;
        }
        let Some(previous) = previous_code_index(tokens, index) else {
            continue;
        };
        let name = tokens[previous]
            .text
            .chars()
            .next()
            .is_some_and(is_identifier_start)
            && tokens[previous].text.chars().all(is_identifier_continue);
        let quoted = tokens[previous].text.starts_with(['"', '\'']);
        let next = (index + 1..tokens.len())
            .find(|next| tokens[*next].is_code() && !tokens[*next].text.trim().is_empty());
        let mapped_modifier = matches!(tokens[previous].text.as_str(), "]" | "+" | "-")
            && next.is_some_and(|next| tokens[next].text == ":");
        let nullable_type = (name || quoted) && next.is_some_and(|next| tokens[next].text == ">");
        if mapped_modifier
            || nullable_type
            || ((name || quoted)
                && next.is_some_and(|next| matches!(next_text(tokens, next), ":" | "," | ")")))
        {
            tokens[index].optional = true;
        }
    }
}

#[inline]
fn next_text(tokens: &[Token], index: usize) -> &str {
    tokens[index].text.as_str()
}
