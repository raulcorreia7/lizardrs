use crate::lex::{Token, TokenKind};

const KEYWORDS: &[&str] = &[
    "if",
    "else",
    "for",
    "while",
    "do",
    "switch",
    "case",
    "default",
    "try",
    "catch",
    "finally",
    "class",
    "interface",
    "enum",
    "trait",
    "record",
    "new",
    "def",
    "in",
    "return",
    "break",
    "continue",
    "throw",
    "assert",
];
const MEMBER_ACCESS: &[&str] = &[".", "?.", "*.", ".&", ".@", "?.@", "::"];
const REGEX_AFTER_WORDS: &[&str] = &[
    "return", "case", "in", "assert", "throw", "else", "yield", "when",
];
const OPERATORS: &[&str] = &[
    "?.@", "?.", "?[", "?:", "?=", "*.", ".&", ".@", "<<=", ">>=", "===", "!==", "||", "&&", "==",
    "!=", "<=", ">=", "->", "=>", "++", "--", "+=", "-=", "...", ":=", "::", "**", "+", "-", "*",
    "/=", "^=", "&=", "|=", "/", "<", ">", "=", "!", "&", "|", "^", "%", "~", "?", ":", ".", ",",
    ";", "(", ")", "[", "]", "{", "}", "@", "#", "\\",
];

pub fn tokenize(source: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let start = if source.starts_with("#!") {
        source.find('\n').unwrap_or(source.len())
    } else {
        0
    };
    if start > 0 {
        tokens.push(token(source, 0, start, TokenKind::Comment));
    }
    code_tokens(source, start, false, &mut tokens);
    tokens
}

fn code_tokens(
    source: &str,
    mut position: usize,
    interpolation: bool,
    output: &mut Vec<Token>,
) -> usize {
    let mut previous: Option<Token> = None;
    let mut brackets = Vec::new();
    while position < source.len() {
        let Some((mut token, end)) = scan_code_token(source, position) else {
            break;
        };
        let opener = string_opener(&token, previous.as_ref(), source, position);
        if let Some(opener) = opener {
            position = string_tokens(source, position, &opener, output);
            previous = Some(Token::new("\"\""));
            continue;
        }

        let text = token.text.clone();
        if matches!(text.as_str(), "(" | "[" | "?[" | "{") {
            brackets.push(text.chars().next_back().expect("nonempty token"));
        } else if matches!(text.as_str(), ")" | "]" | "}") {
            if brackets.is_empty() && interpolation {
                return end;
            }
            brackets.pop();
        }
        if interpolation && matches!(text.as_str(), "||" | "=" | "<<" | ";") {
            token = token.with_in_string();
        }
        if is_keyword(&text)
            && (previous
                .as_ref()
                .is_some_and(|previous| MEMBER_ACCESS.contains(&previous.text.as_str()))
                || map_key_colon(source, end))
        {
            let mut member = Token::member(text.clone());
            member.space_before = token.space_before;
            token = member;
        }
        if text == "\n" && (brackets.is_empty() || brackets.last() == Some(&'{')) {
            previous = None;
        } else if !token.is_whitespace()
            && !token.is_comment()
            && !text.starts_with("//")
            && !text.starts_with("/*")
        {
            previous = Some(token.clone());
        }
        output.push(token);
        position = end;
    }
    source.len()
}

fn string_opener(
    token: &Token,
    previous: Option<&Token>,
    source: &str,
    start: usize,
) -> Option<String> {
    let text = token.text.as_str();
    if matches!(text, "\"" | "\"\"\"" | "$/") {
        return Some(text.to_owned());
    }
    if !matches!(text, "/" | "/=") || !starts_slashy_string(previous) {
        return None;
    }
    slashy_closes(source, start + 1).then(|| "/".to_owned())
}

fn starts_slashy_string(previous: Option<&Token>) -> bool {
    let Some(previous) = previous else {
        return true;
    };
    let text = previous.text.as_str();
    if matches!(text, ")" | "]" | "}" | "++" | "--")
        || text
            .chars()
            .next()
            .is_some_and(|character| matches!(character, '\'' | '"'))
    {
        return false;
    }
    if text
        .chars()
        .next()
        .is_some_and(|character| character.is_alphanumeric() || matches!(character, '_' | '$'))
    {
        return REGEX_AFTER_WORDS.contains(&text);
    }
    true
}

fn slashy_closes(source: &str, mut position: usize) -> bool {
    while position < source.len() {
        let rest = &source[position..];
        if rest.starts_with("\\/") {
            position += 2;
            continue;
        }
        if rest.starts_with('/') {
            return true;
        }
        let character = rest.chars().next().expect("nonempty remainder");
        position += character.len_utf8();
    }
    false
}

fn string_tokens(source: &str, start: usize, opener: &str, output: &mut Vec<Token>) -> usize {
    let mut position = start + opener.len();
    let mut text_start = position;
    loop {
        let Some((special_start, special_end, special)) =
            next_string_special(source, position, opener)
        else {
            output.push(quoted_token(source, text_start, source.len(), start));
            return source.len();
        };
        match special {
            StringSpecial::Newline => {
                output.push(quoted_token(source, text_start, special_start, start));
                return special_start;
            }
            StringSpecial::Close => {
                output.push(quoted_token(source, text_start, special_start, start));
                return special_end;
            }
            StringSpecial::Interpolation => {
                output.push(quoted_token(source, text_start, special_start, start));
                let end = code_tokens(source, special_end, true, output);
                position = end;
                text_start = end;
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StringSpecial {
    Close,
    Newline,
    Interpolation,
}

fn next_string_special(
    source: &str,
    mut position: usize,
    opener: &str,
) -> Option<(usize, usize, StringSpecial)> {
    while position < source.len() {
        let rest = &source[position..];
        if opener == "$/" {
            if rest.starts_with("/$") {
                return Some((position, position + 2, StringSpecial::Close));
            }
            if rest.starts_with("${") {
                return Some((position, position + 2, StringSpecial::Interpolation));
            }
            if rest.starts_with("$$") || rest.starts_with("$/") {
                position += 2;
                continue;
            }
        } else if opener == "/" {
            if rest.starts_with("\\/") {
                position += 2;
                continue;
            }
            if rest.starts_with('/') {
                return Some((position, position + 1, StringSpecial::Close));
            }
            if rest.starts_with("${") {
                return Some((position, position + 2, StringSpecial::Interpolation));
            }
        } else {
            let character = rest.chars().next().expect("nonempty remainder");
            if character == '\\' {
                position += character.len_utf8();
                if let Some(next) = source[position..].chars().next() {
                    position += next.len_utf8();
                }
                continue;
            }
            if opener == "\"" && character == '\n' {
                return Some((position, position + 1, StringSpecial::Newline));
            }
            if (opener == "\"" && rest.starts_with('"'))
                || (opener == "\"\"\"" && rest.starts_with("\"\"\""))
            {
                let width = opener.len();
                return Some((position, position + width, StringSpecial::Close));
            }
            if rest.starts_with("${") {
                return Some((position, position + 2, StringSpecial::Interpolation));
            }
        }
        let character = rest.chars().next().expect("nonempty remainder");
        position += character.len_utf8();
    }
    None
}

fn quoted_token(source: &str, start: usize, end: usize, opener: usize) -> Token {
    let mut token = Token::new(format!("\"{}\"", &source[start..end]));
    token.space_before = source[..opener]
        .chars()
        .next_back()
        .is_some_and(char::is_whitespace);
    token
}

fn scan_code_token(source: &str, start: usize) -> Option<(Token, usize)> {
    let rest = &source[start..];
    if rest.starts_with("/*")
        && let Some(relative) = rest[2..].find("*/")
    {
        let end = start + 2 + relative + 2;
        return Some((token(source, start, end, TokenKind::Comment), end));
    }
    if rest.starts_with("//") {
        let end = rest
            .find('\n')
            .map(|index| start + index)
            .unwrap_or(source.len());
        return Some((token(source, start, end, TokenKind::Comment), end));
    }
    if rest.starts_with("'''")
        && let Some(end) = triple_single_end(source, start)
    {
        return Some((token(source, start, end, TokenKind::Code), end));
    }
    if rest.starts_with("\"\"\"") {
        let end = start + 3;
        return Some((token(source, start, end, TokenKind::Code), end));
    }
    if rest.starts_with('"') {
        let end = start + 1;
        return Some((token(source, start, end, TokenKind::Code), end));
    }
    if rest.starts_with("$/") {
        let end = start + 2;
        return Some((token(source, start, end, TokenKind::Code), end));
    }

    let character = rest.chars().next()?;
    if is_word(character) || character == '$' {
        let end = word_end(source, start);
        let word = &source[start..end];
        if character.is_ascii_digit()
            && !word.contains('$')
            && let Some(end) = number_end(source, start)
        {
            return Some((token(source, start, end, TokenKind::Code), end));
        }
        return Some((token(source, start, end, TokenKind::Code), end));
    }
    if character == '\''
        && let Some(end) = single_quote_end(source, start)
    {
        return Some((token(source, start, end, TokenKind::Code), end));
    }
    if character == '#' {
        let end = start + 1;
        return Some((token(source, start, end, TokenKind::Code), end));
    }
    if character == '<'
        && let Some((end, question)) = parse_type_arguments(source, start, 3)
        && question
        && end > start
    {
        return Some((token(source, start, end, TokenKind::Code), end));
    }
    if rest.starts_with("\\\n") {
        let end = start + 2;
        return Some((token(source, start, end, TokenKind::Code), end));
    }
    if character == '\n' {
        let end = start + 1;
        return Some((Token::newline(), end));
    }
    if character.is_whitespace() {
        let mut end = start + character.len_utf8();
        while end < source.len() {
            let next = source[end..].chars().next().expect("nonempty remainder");
            if next == '\n' || !next.is_whitespace() {
                break;
            }
            end += next.len_utf8();
        }
        return Some((token(source, start, end, TokenKind::Whitespace), end));
    }
    for operator in OPERATORS {
        if rest.starts_with(operator) {
            let end = start + operator.len();
            return Some((token(source, start, end, TokenKind::Code), end));
        }
    }
    let end = start + character.len_utf8();
    Some((token(source, start, end, TokenKind::Code), end))
}

fn token(source: &str, start: usize, end: usize, kind: TokenKind) -> Token {
    let mut token = Token::with_kind(&source[start..end], kind);
    token.space_before = source[..start]
        .chars()
        .next_back()
        .is_some_and(char::is_whitespace);
    token
}

fn is_word(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

fn word_end(source: &str, mut position: usize) -> usize {
    while position < source.len() {
        let character = source[position..]
            .chars()
            .next()
            .expect("nonempty remainder");
        if !is_word(character) && character != '$' {
            break;
        }
        position += character.len_utf8();
    }
    position
}

fn number_end(source: &str, start: usize) -> Option<usize> {
    let mut position = start;
    while position < source.len() {
        let character = source[position..]
            .chars()
            .next()
            .expect("nonempty remainder");
        if is_word(character) {
            position += character.len_utf8();
            continue;
        }
        if character == '\'' {
            let after = position + 1;
            if source[after..]
                .chars()
                .next()
                .is_some_and(|next| next.is_ascii_digit())
            {
                position = after;
                continue;
            }
        }
        break;
    }
    (position > start).then_some(position)
}

fn single_quote_end(source: &str, start: usize) -> Option<usize> {
    let mut position = start + 1;
    while position < source.len() {
        let character = source[position..]
            .chars()
            .next()
            .expect("nonempty remainder");
        if character == '\\' {
            position += 1;
            if let Some(next) = source[position..].chars().next() {
                position += next.len_utf8();
            }
            continue;
        }
        position += character.len_utf8();
        if character == '\'' {
            return Some(position);
        }
    }
    None
}

fn triple_single_end(source: &str, start: usize) -> Option<usize> {
    let mut position = start + 3;
    while position < source.len() {
        let rest = &source[position..];
        if rest.starts_with("\\") {
            position += 1;
            if let Some(next) = source[position..].chars().next() {
                position += next.len_utf8();
            }
            continue;
        }
        if rest.starts_with("'''") {
            return Some(position + 3);
        }
        let character = rest.chars().next().expect("nonempty remainder");
        position += character.len_utf8();
    }
    None
}

fn map_key_colon(source: &str, mut position: usize) -> bool {
    while position < source.len() {
        let character = source[position..]
            .chars()
            .next()
            .expect("nonempty remainder");
        if !matches!(character, ' ' | '\t') {
            break;
        }
        position += character.len_utf8();
    }
    source[position..].starts_with(':') && !source[position + 1..].starts_with(':')
}

fn is_keyword(text: &str) -> bool {
    KEYWORDS.contains(&text)
}

fn skip_whitespace(source: &str, mut position: usize) -> usize {
    while position < source.len() {
        let character = source[position..]
            .chars()
            .next()
            .expect("nonempty remainder");
        if !character.is_whitespace() {
            break;
        }
        position += character.len_utf8();
    }
    position
}

fn skip_annotations(source: &str, mut position: usize) -> usize {
    loop {
        if !source[position..].starts_with('@') {
            return position;
        }
        position += 1;
        let start = position;
        while position < source.len() {
            let character = source[position..]
                .chars()
                .next()
                .expect("nonempty remainder");
            if !is_word(character) && character != '.' {
                break;
            }
            position += character.len_utf8();
        }
        if position == start {
            return position;
        }
        position = skip_whitespace(source, position);
    }
}

fn keyword_at(source: &str, position: usize, keyword: &str) -> bool {
    if !source[position..].starts_with(keyword) {
        return false;
    }
    let after = position + keyword.len();
    source[after..]
        .chars()
        .next()
        .is_none_or(|character| !is_word(character))
}

fn parse_type_arguments(source: &str, start: usize, depth: usize) -> Option<(usize, bool)> {
    if !source[start..].starts_with('<') {
        return None;
    }
    let mut position = start + 1;
    let mut has_question = false;
    loop {
        let (end, question) = parse_type_argument(source, position, depth)?;
        position = end;
        has_question |= question;
        position = skip_whitespace(source, position);
        if source[position..].starts_with(',') {
            position += 1;
            continue;
        }
        if source[position..].starts_with('>') {
            return Some((position + 1, has_question));
        }
        return None;
    }
}

fn parse_type_argument(source: &str, start: usize, depth: usize) -> Option<(usize, bool)> {
    let mut position = skip_whitespace(source, start);
    let annotated = skip_annotations(source, position);
    if source[annotated..].starts_with('?') {
        position = annotated + 1;
        let question = true;
        position = skip_whitespace(source, position);
        if keyword_at(source, position, "extends") || keyword_at(source, position, "super") {
            let keyword_end = if keyword_at(source, position, "extends") {
                position + "extends".len()
            } else {
                position + "super".len()
            };
            let bound = parse_type(
                source,
                skip_whitespace(source, keyword_end),
                depth.saturating_sub(1),
            )?;
            position = bound.0;
            return Some((skip_whitespace(source, position), question || bound.1));
        }
        return Some((position, question));
    }
    let (end, question) = parse_type(source, position, depth.saturating_sub(1))?;
    position = skip_whitespace(source, end);
    let mut question = question;
    if keyword_at(source, position, "extends") || keyword_at(source, position, "super") {
        let keyword_end = if keyword_at(source, position, "extends") {
            position + "extends".len()
        } else {
            position + "super".len()
        };
        let bound = parse_type(
            source,
            skip_whitespace(source, keyword_end),
            depth.saturating_sub(1),
        )?;
        position = skip_whitespace(source, bound.0);
        question |= bound.1;
    }
    Some((position, question))
}

fn parse_type(source: &str, start: usize, depth: usize) -> Option<(usize, bool)> {
    let mut position = skip_annotations(source, start);
    if keyword_at(source, position, "in") || keyword_at(source, position, "out") {
        let width = if keyword_at(source, position, "in") {
            2
        } else {
            3
        };
        position = skip_whitespace(source, position + width);
    }
    let word_start = position;
    while position < source.len() {
        let character = source[position..]
            .chars()
            .next()
            .expect("nonempty remainder");
        if !is_word(character) && character != '.' {
            break;
        }
        position += character.len_utf8();
    }
    if position == word_start {
        return None;
    }
    let mut question = false;
    if depth > 0 {
        let nested = skip_whitespace(source, position);
        if source[nested..].starts_with('<')
            && let Some((end, _)) = parse_type_arguments(source, nested, depth)
        {
            position = end;
        }
    }
    loop {
        let array = skip_whitespace(source, position);
        if !source[array..].starts_with('[') {
            break;
        }
        let close = skip_whitespace(source, array + 1);
        if !source[close..].starts_with(']') {
            break;
        }
        position = close + 1;
    }
    let after_space = skip_whitespace(source, position);
    if source[after_space..].starts_with('?') {
        question = true;
        position = after_space + 1;
    }
    Some((position, question))
}
