use crate::lex::types::{Token, regex_end};

pub(crate) fn finish_ruby_tokens(tokens: Vec<Token>) -> Vec<Token> {
    let mut tokens = normalize_ruby_tokens(tokens);
    mark_ruby_member_names(&mut tokens);
    tokens
}

pub(crate) fn ruby_interpolation_marker(source: &str, start: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    let mut backslashes = 0_usize;
    let mut i = start;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'#' && bytes.get(i + 1) == Some(&b'{') && backslashes.is_multiple_of(2) {
            return Some(i);
        }
        if b == b'\\' {
            backslashes += 1;
        } else {
            backslashes = 0;
        }
        i += 1;
    }
    None
}

fn mark_ruby_member_names(tokens: &mut [Token]) {
    let mut name_follows = false;
    for token in tokens {
        if token.is_whitespace() && !token.is_newline() {
            continue;
        }
        if token.is_newline() {
            name_follows = false;
            continue;
        }
        if name_follows && is_ruby_keyword(&token.text) {
            token.member_name = true;
        }
        name_follows = matches!(token.text.as_str(), "." | "def");
    }
}

fn is_ruby_keyword(text: &str) -> bool {
    matches!(
        text,
        "begin"
            | "end"
            | "do"
            | "then"
            | "def"
            | "class"
            | "module"
            | "it"
            | "not"
            | "in"
            | "if"
            | "unless"
            | "else"
            | "elsif"
            | "elseif"
            | "elif"
            | "case"
            | "when"
            | "while"
            | "until"
            | "for"
            | "foreach"
            | "and"
            | "or"
            | "rescue"
            | "ensure"
            | "try"
            | "catch"
            | "finally"
            | "except"
            | "switch"
            | "with"
            | "return"
            | "yield"
    )
}

fn normalize_ruby_tokens(tokens: Vec<Token>) -> Vec<Token> {
    let tokens = split_ruby_operators(tokens);
    let mut result = Vec::with_capacity(tokens.len());
    let mut index = 0;
    while index < tokens.len() {
        let mut token = tokens[index].clone();

        if token.text == "@" {
            let mut cursor = index + 1;
            while cursor < tokens.len() && tokens[cursor].text == "@" {
                cursor += 1;
            }
            if cursor < tokens.len()
                && tokens[cursor].is_code()
                && is_ruby_name_start(&tokens[cursor].text)
            {
                for part in &tokens[index + 1..=cursor] {
                    token.text.push_str(&part.text);
                }
                index = cursor;
            }
        }
        absorb_ruby_suffixes(&tokens, &mut index, &mut token);

        if ruby_label_base(&token)
            && index + 1 < tokens.len()
            && tokens[index + 1].is_code()
            && tokens[index + 1].text == ":"
        {
            token.text.push(':');
            index += 1;
            result.push(token);
            index += 1;
            continue;
        }

        if token.text == ":" && index + 1 < tokens.len() && tokens[index + 1].is_code() {
            let next = &tokens[index + 1];
            if next.text.starts_with('@') || is_ruby_name_start(&next.text) {
                let mut cursor = index + 1;
                let mut symbol = token.text.clone();
                while cursor < tokens.len() && tokens[cursor].text == "@" {
                    symbol.push('@');
                    cursor += 1;
                }
                if cursor < tokens.len()
                    && tokens[cursor].is_code()
                    && is_ruby_name_start(&tokens[cursor].text)
                {
                    symbol.push_str(&tokens[cursor].text);
                    token.text = symbol;
                    index = cursor;
                    absorb_ruby_suffixes(&tokens, &mut index, &mut token);
                    result.push(token);
                    index += 1;
                    continue;
                }
            } else if matches!(next.text.as_str(), "*" | "**")
                && ruby_operator_colon_allowed(&tokens, index)
            {
                token.text.push_str(&next.text);
                index += 1;
                result.push(token);
                index += 1;
                continue;
            }
        }
        result.push(token);
        index += 1;
    }
    result
}

fn split_ruby_operators(tokens: Vec<Token>) -> Vec<Token> {
    let mut result = Vec::with_capacity(tokens.len());
    let mut prev_label_base = false;
    for token in tokens {
        let is_label = ruby_label_base(&token);
        if prev_label_base && matches!(token.text.as_str(), "::" | "?." | "!=") {
            let (a, b) = match token.text.as_str() {
                "::" => (":", ":"),
                "?." => ("?", "."),
                _ => ("!", "="),
            };
            let mut first = Token::new(a);
            first.space_before = token.space_before;
            result.push(first);
            result.push(Token::new(b));
            prev_label_base = false;
        } else {
            result.push(token);
            prev_label_base = is_label;
        }
    }
    result
}

fn absorb_ruby_suffixes(tokens: &[Token], index: &mut usize, token: &mut Token) {
    while *index + 1 < tokens.len() && tokens[*index + 1].is_code() && ruby_suffix_allowed(token) {
        let suffix = &tokens[*index + 1].text;
        let allowed = (suffix == "?" && !token.text.ends_with('?') && !token.text.ends_with('!'))
            || (suffix == "!" && !token.text.ends_with('!'));
        if !allowed {
            break;
        }
        token.text.push_str(suffix);
        *index += 1;
    }
}

fn ruby_suffix_allowed(token: &Token) -> bool {
    token.is_code()
        && !token.text.starts_with('$')
        && token.text != ":"
        && token.text != "::"
        && token.text.chars().next().is_some_and(|character| {
            character.is_alphabetic() || matches!(character, '_' | '@' | ':')
        })
}

fn ruby_label_base(token: &Token) -> bool {
    token.is_code()
        && token
            .text
            .chars()
            .next()
            .is_some_and(|character| character.is_alphabetic() || character == '_')
        && token
            .text
            .chars()
            .all(|character| character.is_alphanumeric() || character == '_')
}

fn is_ruby_name_start(text: &str) -> bool {
    text.chars()
        .next()
        .is_some_and(|character| character.is_alphabetic() || character == '_')
}

fn ruby_operator_colon_allowed(tokens: &[Token], index: usize) -> bool {
    if index == 0 {
        return true;
    }
    match tokens[index - 1].text.as_str() {
        "?" | "$" => false,
        "\\" if index > 1 && tokens[index - 2].text == "?" => false,
        _ => true,
    }
}

struct RubyHeredocHeader<'a> {
    label: &'a str,
    indent: bool,
    end: usize,
}

pub(crate) fn ruby_append_regex(source: &str) -> bool {
    source.match_indices("<<").any(|(index, _)| {
        let mut horizontal = 0;
        for character in source[index + 2..].chars() {
            if matches!(character, '\r' | '\n') || !character.is_whitespace() {
                break;
            }
            horizontal += character.len_utf8();
        }
        source[index + 2 + horizontal..].starts_with('/')
    })
}

fn ruby_heredoc_header(source: &str, start: usize) -> Option<RubyHeredocHeader<'_>> {
    if !source[start..].starts_with("<<") {
        return None;
    }
    let mut position = start + 2;
    let indent = matches!(source[position..].chars().next(), Some('-' | '~'));
    if indent {
        position += 1;
    }
    let quote = source[position..]
        .chars()
        .next()
        .filter(|character| matches!(character, '\'' | '"' | '`'));
    if let Some(quote) = quote {
        position += quote.len_utf8();
    }
    let label_start = position;
    let first = source[position..].chars().next()?;
    if !first.is_ascii_alphabetic() && first != '_' {
        return None;
    }
    position += first.len_utf8();
    while let Some(character) = source[position..].chars().next() {
        if !character.is_ascii_alphanumeric() && character != '_' {
            break;
        }
        position += character.len_utf8();
    }
    if let Some(quote) = quote {
        if !source[position..].starts_with(quote) {
            return None;
        }
        position += quote.len_utf8();
    }
    Some(RubyHeredocHeader {
        label: &source[label_start..position - quote.map_or(0, char::len_utf8)],
        indent,
        end: position,
    })
}

fn ruby_heredoc_range(
    source: &str,
    header: &RubyHeredocHeader<'_>,
    previous_end: usize,
) -> Option<(usize, usize)> {
    let newline = source[header.end..].find('\n')? + header.end;
    let body_start = newline + 1;
    let search_start = body_start.max(previous_end);
    let mut line_start = search_start;
    if line_start > 0 && !source[..line_start].ends_with('\n') {
        line_start = source[line_start..]
            .find('\n')
            .map(|relative| line_start + relative + 1)
            .unwrap_or(source.len());
    }
    while line_start < source.len() {
        let line_end = source[line_start..]
            .find('\n')
            .map(|relative| line_start + relative)
            .unwrap_or(source.len());
        let line = source[line_start..line_end]
            .strip_suffix('\r')
            .unwrap_or(&source[line_start..line_end]);
        let matches = if header.indent {
            line.trim_start_matches([' ', '\t']) == header.label
        } else {
            line == header.label
        };
        if matches {
            return Some((body_start, line_end));
        }
        if line_end == source.len() {
            break;
        }
        line_start = line_end + 1;
    }
    None
}

fn ruby_append_literal_end(source: &str, start: usize) -> Option<usize> {
    if !source[start..].starts_with("<<") {
        return None;
    }
    let mut position = start + 2;
    for character in source[position..].chars() {
        if matches!(character, '\r' | '\n') || !character.is_whitespace() {
            break;
        }
        position += character.len_utf8();
    }
    if !source[position..].starts_with('/') {
        return None;
    }
    let end = regex_end(&source[position..])?;
    let literal = &source[position..position + end];
    if literal.contains("#{") && literal.matches('{').count() != literal.matches('}').count() {
        return None;
    }
    Some(position + end)
}

pub(crate) fn ruby_documentation_end(
    source: &str,
    start: usize,
    allow_initial: bool,
) -> Option<usize> {
    if start == 0 && !allow_initial {
        return None;
    }
    if start > 0 && !source[..start].ends_with('\n') {
        return None;
    }
    let rest = &source[start..];
    if let Some(after) = rest.strip_prefix("__END__")
        && (after.is_empty() || after.starts_with(['\r', '\n']))
    {
        return Some(source.len());
    }
    if !rest.starts_with("=begin") {
        return None;
    }
    let after = &rest[6..];
    if !after.is_empty() && !after.chars().next().is_some_and(char::is_whitespace) {
        return None;
    }
    let Some(first_newline) = rest.find('\n') else {
        return Some(source.len());
    };
    let mut line_start = start + first_newline + 1;
    while line_start < source.len() {
        let line_end = source[line_start..]
            .find('\n')
            .map(|relative| line_start + relative)
            .unwrap_or(source.len());
        let line = &source[line_start..line_end];
        if let Some(after_end) = line.strip_prefix("=end")
            && (after_end.is_empty() || after_end.chars().next().is_some_and(char::is_whitespace))
        {
            return Some(line_end);
        }
        if line_end == source.len() {
            break;
        }
        line_start = line_end + 1;
    }
    Some(source.len())
}

pub(crate) fn ruby_percent_literal_end(source: &str, start: usize) -> Option<usize> {
    if !source[start..].starts_with('%') {
        return None;
    }
    if let Some(previous) = source[..start].chars().next_back()
        && (previous.is_alphanumeric() || matches!(previous, '_' | ')' | ']' | '}'))
    {
        return None;
    }
    let mut position = start + 1;
    let first = source[position..].chars().next()?;
    let (regex, typed, delimiter) =
        if matches!(first, 'q' | 'Q' | 'w' | 'W' | 'i' | 'I' | 's' | 'x') {
            position += first.len_utf8();
            (false, true, source[position..].chars().next()?)
        } else if first == 'r' {
            position += 1;
            (true, true, source[position..].chars().next()?)
        } else {
            (false, false, first)
        };
    let pair_close = match delimiter {
        '{' => Some('}'),
        '(' => Some(')'),
        '[' => Some(']'),
        '<' => Some('>'),
        _ => None,
    };
    if pair_close.is_none()
        && (delimiter.is_alphanumeric()
            || matches!(delimiter, '_' | ')' | ']' | '}' | '>')
            || delimiter.is_whitespace()
            || (!typed && delimiter == '='))
    {
        return None;
    }
    position += delimiter.len_utf8();
    if let Some(close) = pair_close {
        let mut depth = 1_usize;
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
            if character == delimiter {
                depth += 1;
            } else if character == close {
                depth -= 1;
                if depth == 0 {
                    position += character.len_utf8();
                    if regex {
                        while source[position..]
                            .chars()
                            .next()
                            .is_some_and(|next| next.is_ascii_lowercase())
                        {
                            position += 1;
                        }
                    }
                    return Some(position);
                }
            }
            position += character.len_utf8();
        }
        return None;
    }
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
        if character == delimiter {
            position += character.len_utf8();
            if regex {
                while source[position..]
                    .chars()
                    .next()
                    .is_some_and(|next| next.is_ascii_lowercase())
                {
                    position += 1;
                }
            }
            return Some(position);
        }
        if !regex && matches!(character, '\r' | '\n') {
            return None;
        }
        position += character.len_utf8();
    }
    None
}

fn ruby_quoted_end(source: &str, start: usize) -> usize {
    let quote = source[start..].chars().next().expect("quoted start");
    let mut position = start + quote.len_utf8();
    while position < source.len() {
        let character = source[position..]
            .chars()
            .next()
            .expect("nonempty remainder");
        if character == '\\' {
            position += character.len_utf8();
            if let Some(next) = source[position..].chars().next() {
                position += next.len_utf8();
            }
            continue;
        }
        position += character.len_utf8();
        if character == quote {
            break;
        }
    }
    position
}

pub(crate) fn ruby_heredoc_ranges(source: &str, fragment: bool) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut position = 0;
    let mut heredoc_start = 0;
    let mut heredoc_end = 0;
    let mut can_regex = true;
    let mut expect_property = false;
    while position < source.len() {
        let rest = &source[position..];
        let character = rest.chars().next().expect("nonempty remainder");
        let in_heredoc = position >= heredoc_start && position < heredoc_end;
        if let Some(end) = ruby_documentation_end(source, position, !fragment) {
            position = end;
            continue;
        }
        if character.is_whitespace() {
            position += character.len_utf8();
            continue;
        }
        if character == '%'
            && let Some(end) = ruby_percent_literal_end(source, position)
        {
            position = end;
            can_regex = false;
            expect_property = false;
            continue;
        }
        if character == '#' {
            position += rest.find(['\r', '\n']).unwrap_or(rest.len());
            continue;
        }
        if !in_heredoc && character == '<' && !expect_property {
            if let Some(header) = ruby_heredoc_header(source, position) {
                if let Some((start, end)) = ruby_heredoc_range(source, &header, heredoc_end) {
                    heredoc_start = start;
                    heredoc_end = end;
                    ranges.push((start, end));
                }
            } else if let Some(end) = ruby_append_literal_end(source, position) {
                position = end;
                can_regex = false;
                expect_property = false;
                continue;
            }
        }
        if character == ':' && rest.starts_with("::") {
            position += 2;
            can_regex = false;
            expect_property = true;
            continue;
        }
        if character == '\\' && expect_property && rest[1..].starts_with(['\r', '\n']) {
            position += 1;
            continue;
        }
        if character == '/'
            && can_regex
            && let Some(end) = regex_end(rest)
        {
            position += end;
            can_regex = false;
            expect_property = false;
            continue;
        }
        if matches!(character, '\'' | '"') {
            position = ruby_quoted_end(source, position);
            can_regex = false;
            expect_property = false;
            continue;
        }
        if character.is_alphabetic() || matches!(character, '_' | '$') {
            let end = rest
                .char_indices()
                .find_map(|(index, next)| {
                    (!(next.is_alphanumeric() || matches!(next, '_' | '$'))).then_some(index)
                })
                .unwrap_or(rest.len());
            let word = &rest[..end];
            if expect_property {
                can_regex = false;
                expect_property = false;
            } else {
                can_regex = matches!(
                    word,
                    "return"
                        | "typeof"
                        | "instanceof"
                        | "in"
                        | "new"
                        | "delete"
                        | "void"
                        | "throw"
                        | "case"
                        | "do"
                        | "else"
                        | "yield"
                        | "if"
                        | "unless"
                        | "elsif"
                        | "when"
                        | "while"
                        | "until"
                        | "and"
                        | "or"
                        | "not"
                        | "then"
                        | "next"
                        | "break"
                );
            }
            position += end;
            continue;
        }
        if character.is_ascii_digit() {
            position += character.len_utf8();
            while let Some(next) = source[position..].chars().next() {
                if !next.is_alphanumeric() && !matches!(next, '.' | '_') {
                    break;
                }
                position += next.len_utf8();
            }
            can_regex = false;
            expect_property = false;
            continue;
        }
        match character {
            '(' | '[' | '{' | '=' | ',' | '?' | ':' | '!' | '&' | '|' | ';' => {
                can_regex = true;
                expect_property = false;
            }
            ')' | ']' | '}' => {
                can_regex = false;
                expect_property = false;
            }
            '.' => {
                can_regex = false;
                expect_property = true;
            }
            '@' => {
                while source[position..].starts_with('@') {
                    position += 1;
                }
                can_regex = false;
                expect_property = true;
                continue;
            }
            '+' | '-' | '*' | '%' | '~' | '^' => {
                can_regex = true;
                expect_property = false;
            }
            _ => {
                can_regex = false;
                expect_property = false;
            }
        }
        position += character.len_utf8();
    }
    ranges
}

pub(crate) fn ruby_unbalanced_interpolation(text: &str) -> bool {
    let Some(start) = text.find("#{") else {
        return false;
    };
    let mut depth = 0_usize;
    let mut quote = None;
    let mut escaped = false;
    for character in text[start + 2..].chars() {
        if escaped {
            escaped = false;
            continue;
        }
        if character == '\\' {
            escaped = true;
            continue;
        }
        if let Some(delimiter) = quote {
            if character == delimiter {
                quote = None;
            }
            continue;
        }
        if matches!(character, '\'' | '"') {
            quote = Some(character);
        } else if character == '{' {
            depth += 1;
        } else if character == '}' {
            if depth == 0 {
                return false;
            }
            depth -= 1;
            if depth == 0 {
                return false;
            }
        }
    }
    true
}

pub(crate) fn ruby_method_append(tokens: &[Token], shift: usize) -> bool {
    let mut cursor = shift;
    let mut continued = false;
    while cursor > 0 {
        cursor -= 1;
        let token = &tokens[cursor];
        if token.is_whitespace() || token.is_comment() || token.is_newline() {
            continue;
        }
        if token.text == "\\" && !continued {
            continued = true;
            continue;
        }
        return matches!(token.text.as_str(), "." | ":" | "::");
    }
    false
}
