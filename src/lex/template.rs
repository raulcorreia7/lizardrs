use crate::lex::token::tokenize_with_options_into;
use crate::lex::types::{Token, TokenizeOptions, regex_end};

pub(crate) fn tokenize_atomic(
    source: &str,
    options: TokenizeOptions,
    tokenize_expr: fn(&str) -> Vec<Token>,
) -> Vec<Token> {
    let mut result = Vec::new();
    let mut position = 0;
    while let Some(start) = find_template_start(source, position) {
        tokenize_with_options_into(&source[position..start], options, &mut result);
        let (end, expressions) = template_end(source, start);
        let mut token = Token::new(&source[start..end]);
        if let Some(expressions) = expressions {
            let mut interpolation_tokens = Vec::new();
            for (expression_start, expression_end) in expressions {
                interpolation_tokens
                    .extend(tokenize_expr(&source[expression_start..expression_end]));
            }
            token.interpolation_tokens = interpolation_tokens;
        }
        result.push(token);
        position = end;
    }
    tokenize_with_options_into(&source[position..], options, &mut result);
    result
}

pub(crate) fn tokenize_javascript(
    source: &str,
    options: TokenizeOptions,
    tokenize_expr: fn(&str) -> Vec<Token>,
) -> Vec<Token> {
    let mut result = Vec::new();
    let mut position = 0;
    while let Some(start) = find_template_start(source, position) {
        tokenize_with_options_into(&source[position..start], options, &mut result);
        let (end, expressions) = template_end(source, start);
        if let Some(expressions) = expressions {
            result.extend(split_template(
                source,
                start,
                end,
                &expressions,
                tokenize_expr,
            ));
        } else {
            result.push(Token::new(&source[start..end]));
        }
        position = end;
    }
    tokenize_with_options_into(&source[position..], options, &mut result);
    result
}

fn find_template_start(source: &str, mut position: usize) -> Option<usize> {
    let mut can_regex = true;
    while position < source.len() {
        let rest = &source[position..];
        let character = rest.chars().next().expect("nonempty remainder");
        if character == '`' {
            return Some(position);
        }
        if character.is_whitespace() {
            position += character.len_utf8();
            continue;
        }
        if rest.starts_with("//") {
            position = line_comment_end(source, position);
            continue;
        }
        if rest.starts_with("/*") {
            position = block_comment_end(source, position);
            continue;
        }
        if character == '\'' || character == '"' {
            position = quoted_end(source, position);
            can_regex = false;
            continue;
        }
        if character == '/'
            && can_regex
            && let Some(end) = regex_end(rest)
        {
            position += end;
            can_regex = false;
            continue;
        }
        if is_identifier_start(character) {
            let end = identifier_end(source, position);
            can_regex = regex_keyword(&source[position..end]);
            position = end;
            continue;
        }
        if character.is_ascii_digit() {
            position = number_end(source, position);
            can_regex = false;
            continue;
        }
        can_regex = regex_operator(character);
        position += character.len_utf8();
    }
    None
}

fn template_end(source: &str, start: usize) -> (usize, Option<Vec<(usize, usize)>>) {
    let mut expressions = Vec::new();
    let mut position = start + 1;
    while position < source.len() {
        let rest = &source[position..];
        let character = rest.chars().next().expect("nonempty remainder");
        if character == '\\' {
            position = escaped_end(source, position);
            continue;
        }
        if character == '`' {
            return (position + 1, Some(expressions));
        }
        if rest.starts_with("${") {
            let expression_start = position + 2;
            let Some((expression_end, next)) = expression_end(source, expression_start) else {
                return (source.len(), None);
            };
            expressions.push((expression_start, expression_end));
            position = next;
            continue;
        }
        position += character.len_utf8();
    }
    (source.len(), None)
}

fn expression_end(source: &str, start: usize) -> Option<(usize, usize)> {
    let mut depth = 1_usize;
    let mut position = start;
    let mut can_regex = true;
    while position < source.len() {
        let rest = &source[position..];
        let character = rest.chars().next().expect("nonempty remainder");
        if character.is_whitespace() {
            position += character.len_utf8();
            continue;
        }
        if rest.starts_with("//") {
            position = line_comment_end(source, position);
            continue;
        }
        if rest.starts_with("/*") {
            position = block_comment_end(source, position);
            continue;
        }
        if character == '\'' || character == '"' {
            position = quoted_end(source, position);
            can_regex = false;
            continue;
        }
        if character == '`' {
            let (end, expressions) = template_end(source, position);
            expressions.as_ref()?;
            position = end;
            can_regex = false;
            continue;
        }
        if character == '/'
            && can_regex
            && let Some(end) = regex_end(rest)
        {
            position += end;
            can_regex = false;
            continue;
        }
        if character == '{' {
            depth += 1;
            can_regex = true;
            position += 1;
            continue;
        }
        if character == '}' {
            depth -= 1;
            if depth == 0 {
                return Some((position, position + 1));
            }
            can_regex = false;
            position += 1;
            continue;
        }
        if is_identifier_start(character) {
            let end = identifier_end(source, position);
            can_regex = regex_keyword(&source[position..end]);
            position = end;
            continue;
        }
        if character.is_ascii_digit() {
            position = number_end(source, position);
            can_regex = false;
            continue;
        }
        can_regex = !matches!(character, ')' | ']' | '.');
        position += character.len_utf8();
    }
    None
}

fn split_template(
    source: &str,
    start: usize,
    end: usize,
    expressions: &[(usize, usize)],
    tokenize_expr: fn(&str) -> Vec<Token>,
) -> Vec<Token> {
    let mut result = vec![Token::new("`")];
    let mut position = start + 1;
    for (expression_start, expression_end) in expressions {
        let text_end = expression_start - 2;
        if position < text_end {
            result.push(Token::new(format!("`{}`", &source[position..text_end])));
        }
        result.push(Token::new("${").with_interpolation_delimiter());
        let expression = &source[*expression_start..*expression_end];
        let mut token = Token::new(expression);
        token.interpolation_tokens = tokenize_expr(expression);
        result.push(token);
        result.push(Token::new("}").with_interpolation_delimiter());
        position = expression_end + 1;
    }
    if position < end - 1 {
        result.push(Token::new(format!("`{}`", &source[position..end - 1])));
    }
    result.push(Token::new("`"));
    result
}

fn quoted_end(source: &str, start: usize) -> usize {
    let quote = source[start..].chars().next().expect("quote");
    let mut position = start + quote.len_utf8();
    while position < source.len() {
        let character = source[position..]
            .chars()
            .next()
            .expect("nonempty remainder");
        if character == '\\' {
            position = escaped_end(source, position);
            continue;
        }
        position += character.len_utf8();
        if character == quote {
            break;
        }
    }
    position
}

fn escaped_end(source: &str, start: usize) -> usize {
    let mut position = start + 1;
    if position < source.len() {
        position += source[position..]
            .chars()
            .next()
            .expect("nonempty remainder")
            .len_utf8();
    }
    position
}

fn line_comment_end(source: &str, start: usize) -> usize {
    source[start..]
        .char_indices()
        .find_map(|(index, character)| {
            (matches!(character, '\n' | '\r' | '\u{2028}' | '\u{2029}')).then_some(start + index)
        })
        .unwrap_or(source.len())
}

fn block_comment_end(source: &str, start: usize) -> usize {
    source[start + 2..]
        .find("*/")
        .map(|index| start + 2 + index + 2)
        .unwrap_or(source.len())
}

fn identifier_end(source: &str, start: usize) -> usize {
    source[start..]
        .char_indices()
        .find_map(|(index, character)| {
            (!is_identifier_continue(character)).then_some(start + index)
        })
        .unwrap_or(source.len())
}

fn number_end(source: &str, start: usize) -> usize {
    source[start..]
        .char_indices()
        .find_map(|(index, character)| {
            (!(character.is_ascii_alphanumeric() || matches!(character, '_' | '.' | '\'')))
                .then_some(start + index)
        })
        .unwrap_or(source.len())
}

fn is_identifier_start(character: char) -> bool {
    character.is_alphabetic() || matches!(character, '_' | '$')
}

fn is_identifier_continue(character: char) -> bool {
    character.is_alphanumeric() || matches!(character, '_' | '$')
}

fn regex_keyword(word: &str) -> bool {
    matches!(
        word,
        "return"
            | "throw"
            | "case"
            | "delete"
            | "void"
            | "typeof"
            | "instanceof"
            | "in"
            | "of"
            | "yield"
            | "await"
            | "else"
            | "do"
    )
}

fn regex_operator(character: char) -> bool {
    !matches!(character, ')' | ']' | '.')
}
