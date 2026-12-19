#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    Code,
    Regex,
    Comment,
    Whitespace,
    Newline,
    Preprocessor,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub text: String,
    pub kind: TokenKind,
    pub member_name: bool,
    pub optional: bool,
    pub ignored_condition: bool,
    pub space_before: bool,
    pub interpolation_tokens: Vec<Token>,
    pub interpolation_delimiter: bool,
}

impl Token {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            kind: TokenKind::Code,
            member_name: false,
            optional: false,
            ignored_condition: false,
            space_before: false,
            interpolation_tokens: Vec::new(),
            interpolation_delimiter: false,
        }
    }

    fn with_kind(text: impl Into<String>, kind: TokenKind) -> Self {
        Self {
            text: text.into(),
            kind,
            member_name: false,
            optional: false,
            ignored_condition: false,
            space_before: false,
            interpolation_tokens: Vec::new(),
            interpolation_delimiter: false,
        }
    }

    pub fn member(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            kind: TokenKind::Code,
            member_name: true,
            optional: false,
            ignored_condition: false,
            space_before: false,
            interpolation_tokens: Vec::new(),
            interpolation_delimiter: false,
        }
    }

    pub fn with_optional(mut self) -> Self {
        self.optional = true;
        self
    }

    pub fn with_ignored_condition(mut self) -> Self {
        self.ignored_condition = true;
        self
    }

    pub fn with_interpolation_delimiter(mut self) -> Self {
        self.interpolation_delimiter = true;
        self
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn is_whitespace(&self) -> bool {
        self.kind == TokenKind::Whitespace
    }

    pub fn is_newline(&self) -> bool {
        self.kind == TokenKind::Newline
    }

    pub fn is_comment(&self) -> bool {
        self.kind == TokenKind::Comment
    }

    pub fn is_code(&self) -> bool {
        matches!(
            self.kind,
            TokenKind::Code | TokenKind::Regex | TokenKind::Preprocessor
        )
    }

    pub fn newline() -> Self {
        Self::with_kind("\n", TokenKind::Newline)
    }

    pub fn newline_count(&self) -> i64 {
        self.text.chars().filter(|character| *character == '\n').count() as i64
    }
}

#[derive(Clone, Copy, Debug)]
pub struct TokenizeOptions {
    pub c_comments: bool,
    pub hash_comments: bool,
    pub nested_comments: bool,
    pub macros: bool,
    pub triple_quotes: bool,
    pub backtick_strings: bool,
    pub regex_literals: bool,
    pub plain_templates: bool,
    pub jsx_regex: bool,
    pub collapse_shift_operators: bool,
    pub javascript_numbers: bool,
    pub c_family: bool,
    pub cpp_raw_strings: bool,
}

impl Default for TokenizeOptions {
    fn default() -> Self {
        Self {
            c_comments: true,
            hash_comments: false,
            nested_comments: false,
            macros: true,
            triple_quotes: false,
            backtick_strings: false,
            regex_literals: false,
            plain_templates: false,
            jsx_regex: false,
            collapse_shift_operators: false,
            javascript_numbers: false,
            c_family: false,
            cpp_raw_strings: false,
        }
    }
}

pub fn tokenize(source: &str) -> Vec<Token> {
    tokenize_with_options(source, TokenizeOptions::default())
}

pub fn tokenize_c_like(source: &str) -> Vec<Token> {
    tokenize_with_options(
        source,
        TokenizeOptions {
            cpp_raw_strings: true,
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
            ..TokenizeOptions::default()
        },
    )
}

fn c_family_digraph_end(source: &str) -> Option<usize> {
    if source.starts_with('<') {
        let colon = c_line_splices_end(source, 1);
        if !source[colon..].starts_with(':') {
            return None;
        }
        let end = colon + 1;
        let second_colon = c_line_splices_end(source, end);
        if source[second_colon..].starts_with(':') {
            let after_second = c_line_splices_end(source, second_colon + 1);
            if !matches!(source[after_second..].chars().next(), Some(':' | '>')) {
                return None;
            }
        }
        return Some(end);
    }
    if source.starts_with(':') {
        let end = c_line_splices_end(source, 1);
        let character = source[end..].chars().next()?;
        if matches!(character, ':' | '>') {
            return Some(end + character.len_utf8());
        }
    }
    None
}

fn c_line_splices_end(source: &str, mut position: usize) -> usize {
    while position < source.len() {
        let start = position;
        let rest = &source[position..];
        if rest.starts_with('\\') {
            position += 1;
        } else if rest.starts_with("??/") {
            position += 3;
        } else {
            break;
        }
        while let Some(character) = source[position..].chars().next() {
            if matches!(character, '\r' | '\n') || !character.is_whitespace() {
                break;
            }
            position += character.len_utf8();
        }
        if source[position..].starts_with("\r\n") {
            position += 2;
        } else if source[position..].starts_with('\n') {
            position += 1;
        } else {
            position = start;
            break;
        }
    }
    position
}

pub fn tokenize_javascript(source: &str) -> Vec<Token> {
    let options = TokenizeOptions {
        regex_literals: true,
        plain_templates: !source.contains("${"),
        javascript_numbers: true,
        ..TokenizeOptions::default()
    };
    let tokens = if source.contains('`') && source.contains("${") {
        crate::template::tokenize_javascript(source, options)
    } else {
        tokenize_with_options(source, options)
    };
    finish_javascript_tokens(tokens)
}

pub fn tokenize_tsx(source: &str) -> Vec<Token> {
    let options = TokenizeOptions {
        regex_literals: true,
        backtick_strings: true,
        jsx_regex: true,
        javascript_numbers: true,
        ..TokenizeOptions::default()
    };
    let tokens = if source.contains('`') && source.contains("${") {
        crate::template::tokenize_atomic(source, options)
    } else {
        tokenize_with_options(source, options)
    };
    finish_javascript_tokens(tokens)
}

fn finish_javascript_tokens(tokens: Vec<Token>) -> Vec<Token> {
    let mut tokens = combine_javascript_optional_names(split_nullish_assignments(tokens));
    mark_spaced_javascript_optional_tokens(&mut tokens);
    tokens
}

fn javascript_number_end(source: &str) -> usize {
    let bytes = source.as_bytes();
    for (prefix, radix) in [("0x", 16), ("0X", 16), ("0b", 2), ("0B", 2), ("0o", 8), ("0O", 8)] {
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
        if token.text == "??=" {
            let mut coalesce = token;
            coalesce.text = "??".to_owned();
            let assign = Token::new("=");
            result.push(coalesce);
            result.push(assign);
        } else {
            result.push(token);
        }
    }
    result
}

pub fn tokenize_script(source: &str) -> Vec<Token> {
    tokenize_with_options(
        source,
        TokenizeOptions {
            c_comments: false,
            hash_comments: true,
            nested_comments: false,
            macros: false,
            triple_quotes: true,
            backtick_strings: true,
            regex_literals: false,
            plain_templates: false,
            jsx_regex: false,
            collapse_shift_operators: false,
            javascript_numbers: false,
            c_family: false,
            cpp_raw_strings: false,
        },
    )
}

pub fn tokenize_rust(source: &str) -> Vec<Token> {
    let mut tokens = tokenize_with_options(
        source,
        TokenizeOptions {
            nested_comments: true,
            macros: false,
            ..TokenizeOptions::default()
        },
    );
    mark_rust_closures(&mut tokens);
    tokens
}

fn mark_rust_closures(tokens: &mut [Token]) {
    let openers = [
        "(", "[", "{", ",", ";", ":", "=", "=>", "->", "&&", "||", "|", "move",
        "async", "return",
    ];
    let mut last: Option<String> = None;
    for token in tokens.iter_mut() {
        if token.is_whitespace() || token.is_newline() {
            continue;
        }
        if token.is_comment() {
            continue;
        }
        let original = token.text.clone();
        if original == "||" && last.as_deref().is_some_and(|last| openers.contains(&last)) {
            token.text = "|".to_owned();
        }
        last = Some(original);
    }
}

pub fn tokenize_with_options(source: &str, options: TokenizeOptions) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut position = 0;
    let regex_jump_scan = options.regex_literals && !options.jsx_regex && has_operator_slash(source);
    while position < source.len() {
        let rest = &source[position..];
        let character = rest.chars().next().expect("nonempty remainder");

        if character == '\n' || character == '\r' {
            let width = if character == '\r' && rest.starts_with("\r\n") {
                2
            } else {
                character.len_utf8()
            };
            tokens.push(Token::with_kind("\n", TokenKind::Newline));
            position += width;
            continue;
        }

        if options.c_comments && rest.starts_with("//") {
            let end = rest.find('\n').unwrap_or(rest.len());
            tokens.push(Token::with_kind(&rest[..end], TokenKind::Comment));
            position += end;
            continue;
        }

        if options.c_comments && rest.starts_with("/*") {
            let end = block_comment_end(rest, options.nested_comments);
            tokens.push(Token::with_kind(&rest[..end], TokenKind::Comment));
            position += end;
            continue;
        }

        if options.hash_comments && character == '#' {
            let end = rest.find('\n').unwrap_or(rest.len());
            tokens.push(Token::with_kind(&rest[..end], TokenKind::Comment));
            position += end;
            continue;
        }

        if options.macros && character == '#' {
            let mut end = 0;
            for (index, next) in rest.char_indices() {
                if next == '\n' {
                    let continued = rest[..index].chars().next_back() == Some('\\');
                    if !continued {
                        break;
                    }
                }
                end = index + next.len_utf8();
            }
            if end == 0 {
                end = rest.len();
            }
            tokens.push(Token::with_kind(&rest[..end], TokenKind::Preprocessor));
            position += end;
            continue;
        }

        if options.cpp_raw_strings {
            if let Some(end) = cpp_raw_string_end(rest) {
                tokens.push(Token::new(&rest[..end]));
                position += end;
                continue;
            }
        }

        if options.plain_templates && character == '`' {
            let end = delimited_string_end(rest, '`');
            if end > 1 {
                tokens.push(Token::new("`"));
                tokens.push(Token::new(&rest[..end]));
                tokens.push(Token::new("`"));
                position += end;
                continue;
            }
        }

        if options.regex_literals && character == '/' {
            let allowed = regex_allowed(&tokens, options.jsx_regex)
                || (regex_jump_scan && after_jump_statement(&tokens));
            if allowed {
                if let Some(end) = regex_end(rest) {
                    tokens.push(Token::with_kind(&rest[..end], TokenKind::Regex));
                    position += end;
                    continue;
                }
            }
        }

        if character.is_whitespace() {
            let end = rest
                .char_indices()
                .find_map(|(index, next)| {
                    (next == '\n' || next == '\r' || !next.is_whitespace()).then_some(index)
                })
                .unwrap_or(rest.len());
            tokens.push(Token::with_kind(&rest[..end], TokenKind::Whitespace));
            position += end;
            continue;
        }

        if let Some(end) = string_end(rest, options) {
            tokens.push(Token::new(&rest[..end]));
            position += end;
            continue;
        }

        if character.is_ascii_digit() {
            let end = if options.javascript_numbers {
                let mut end = javascript_number_end(rest);
                while let Some(next) = rest[end..].chars().next() {
                    if !is_identifier_continue(next) {
                        break;
                    }
                    end += next.len_utf8();
                }
                end
            } else {
                rest.char_indices()
                    .find_map(|(index, next)| {
                        (!(next.is_ascii_alphanumeric() || matches!(next, '_' | '.' | '\'')))
                            .then_some(index)
                    })
                    .unwrap_or(rest.len())
            };
            tokens.push(Token::new(&rest[..end]));
            position += end;
            continue;
        }

        if is_identifier_start(character) {
            let end = rest
                .char_indices()
                .find_map(|(index, next)| (!is_identifier_continue(next)).then_some(index))
                .unwrap_or(rest.len());
            tokens.push(Token::new(&rest[..end]));
            position += end;
            continue;
        }

        if options.c_family {
            if let Some(end) = c_family_digraph_end(rest) {
                tokens.push(Token::new(&rest[..end]));
                position += end;
                continue;
            }
        }

        let operator = OPERATORS
            .iter()
            .find(|operator| {
                let text = **operator;
                rest.starts_with(text)
                    && (options.collapse_shift_operators || (text != "<<" && text != ">>"))
            })
            .copied()
            .unwrap_or_else(|| &rest[..character.len_utf8()]);
        tokens.push(Token::new(operator));
        position += operator.len();
    }
    mark_token_spacing(source, &mut tokens, options.javascript_numbers);
    tokens
}

fn combine_javascript_optional_names(tokens: Vec<Token>) -> Vec<Token> {
    let capacity = tokens.len();
    let mut tokens = tokens.into_iter().peekable();
    let mut result: Vec<Token> = Vec::with_capacity(capacity);
    while let Some(token) = tokens.next() {
        let adjacent_name = token.text == "?"
            && !token.space_before
            && !result.is_empty()
            && {
                let previous = result.last_mut().expect("nonempty result");
                let name = !previous.text.is_empty()
                    && previous.text.chars().all(|character| {
                        character.is_alphanumeric() || character == '_'
                    });
                name || previous.text.starts_with('\"') || previous.text.starts_with('\'')
            };
        if adjacent_name {
            let mut pending = Vec::new();
            while tokens.peek().is_some_and(|next| {
                next.is_whitespace() || next.is_newline()
            }) {
                pending.push(tokens.next().expect("peeked token"));
            }
            if tokens.peek().is_none_or(|next| {
                matches!(next.text.as_str(), ":" | "," | ")")
            }) {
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

fn has_operator_slash(source: &str) -> bool {
    if !source.contains('/') {
        return false;
    }
    for (index, character) in source.char_indices() {
        if !matches!(character, '+' | '<' | '>' | '/') {
            continue;
        }
        let after = index + character.len_utf8();
        if character != '/' && source[after..].starts_with('/') {
            let end = after + 1;
            if !source[end..].starts_with(['*', '/']) {
                return true;
            }
        }
        let mut cursor = after;
        while let Some(end) = operator_trivia_end(source, cursor) {
            cursor = end;
            if source[cursor..].starts_with('/') {
                let slash_end = cursor + 1;
                if !source[slash_end..].starts_with(['*', '/']) {
                    return true;
                }
            }
        }
    }
    false
}

fn operator_trivia_end(source: &str, position: usize) -> Option<usize> {
    let character = source[position..].chars().next()?;
    if character.is_whitespace() || character == '\u{feff}' {
        return Some(position + character.len_utf8());
    }
    let rest = &source[position..];
    if rest.starts_with("/*") {
        return Some(position + 2 + rest[2..].find("*/")? + 2);
    }
    if rest.starts_with("//") {
        for (offset, character) in rest[2..].char_indices() {
            if matches!(character, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
                return Some(position + 2 + offset + character.len_utf8());
            }
        }
    }
    None
}

fn after_jump_statement(tokens: &[Token]) -> bool {
    let Some(previous) = previous_code_index(tokens, tokens.len()) else {
        return false;
    };
    if !tokens[previous + 1..]
        .iter()
        .any(|token| token.is_newline() || token.newline_count() > 0)
    {
        return false;
    }
    if matches!(tokens[previous].text.as_str(), "break" | "continue") {
        return jump_receiver_allowed(tokens, previous);
    }

    let mut label_start = previous;
    while label_start > 0 {
        let prior = label_start - 1;
        if !tokens[prior].is_code() || tokens[prior].text.trim().is_empty() {
            break;
        }
        label_start = prior;
    }
    let Some(jump) = previous_code_index(tokens, label_start) else {
        return false;
    };
    if !matches!(tokens[jump].text.as_str(), "break" | "continue")
        || tokens[jump + 1..label_start]
            .iter()
            .any(|token| token.is_newline() || token.newline_count() > 0)
    {
        return false;
    }
    let mut label = String::new();
    for token in &tokens[label_start..=previous] {
        if !token.is_code() {
            return false;
        }
        label.push_str(&token.text);
    }
    valid_jump_label(&label) && jump_receiver_allowed(tokens, jump)
}

fn jump_receiver_allowed(tokens: &[Token], jump: usize) -> bool {
    let Some(receiver) = previous_code_index(tokens, jump) else {
        return true;
    };
    let text = &tokens[receiver].text;
    !text.ends_with('.') && !text.ends_with('#')
}

fn valid_jump_label(label: &str) -> bool {
    let mut characters = label.chars().peekable();
    while let Some(character) = characters.next() {
        if character == '\\' {
            if characters.next() != Some('u') {
                return false;
            }
            if characters.peek() == Some(&'{') {
                characters.next();
                let mut digits = 0;
                let mut closed = false;
                while let Some(&next) = characters.peek() {
                    if next == '}' {
                        characters.next();
                        closed = true;
                        break;
                    }
                    if !next.is_ascii_hexdigit() {
                        return false;
                    }
                    digits += 1;
                    characters.next();
                }
                if digits == 0 || !closed {
                    return false;
                }
            } else {
                for _ in 0..4 {
                    if !characters
                        .next()
                        .is_some_and(|character| character.is_ascii_hexdigit())
                    {
                        return false;
                    }
                }
            }
        } else if character.is_ascii()
            && !(character.is_alphanumeric() || matches!(character, '_' | '$'))
        {
            return false;
        }
    }
    true
}

fn regex_allowed(tokens: &[Token], jsx: bool) -> bool {
    let Some((previous_index, previous)) = tokens
        .iter()
        .enumerate()
        .rev()
        .find(|(_, token)| token.is_code() && !token.text.trim().is_empty())
    else {
        return true;
    };
    let previous_previous = previous_code_index(tokens, previous_index);
    let text = previous.text.as_str();
    if previous_previous.is_some_and(|index| tokens[index].text == "/") {
        return false;
    }
    if previous.kind == TokenKind::Regex
        || text.starts_with('"')
        || text.starts_with('\'')
        || text.starts_with('`')
        || text.chars().next().is_some_and(|character| character.is_ascii_digit())
        || (text.starts_with('.')
            && text.chars().nth(1).is_some_and(|character| character.is_ascii_digit()))
    {
        return false;
    }
    if text == ")" {
        return !jsx && closes_control_header(tokens, previous_index);
    }
    if jsx && text == "+" {
        return false;
    }
    if text == ">" && has_matching_angle(tokens, previous_index) {
        return false;
    }
    if text == "!" {
        return !previous_previous.is_some_and(|index| is_operand_end(&tokens[index]));
    }
    if matches!(text, "]" | "}" | "++" | "--" | "." | "?.") {
        return false;
    }
    if previous_previous.is_some_and(|index| {
        matches!(tokens[index].text.as_str(), "." | "?.")
    }) {
        return false;
    }
    if text.chars().next().is_some_and(is_identifier_start) {
        if text == "in" {
            return true;
        }
        if text == "of" {
            return inside_for_header(tokens, previous_index);
        }
        if matches!(text, "yield" | "await") {
            if function_parameter_named(tokens, previous_index, text) {
                return false;
            }
            return !previous_previous
                .is_some_and(|index| is_binary_operator(&tokens[index].text));
        }
        return matches!(
            text,
            "return" | "throw" | "case" | "delete" | "void" | "typeof" | "instanceof"
                | "new" | "else" | "do"
        );
    }
    true
}

fn previous_code_index(tokens: &[Token], before: usize) -> Option<usize> {
    (0..before).rev().find(|index| {
        tokens[*index].is_code() && !tokens[*index].text.trim().is_empty()
    })
}

fn is_operand_end(token: &Token) -> bool {
    if token.kind == TokenKind::Regex
        || token.text.starts_with('"')
        || token.text.starts_with('\'')
        || token.text.starts_with('`')
        || token.text.chars().next().is_some_and(|character| character.is_ascii_digit())
        || matches!(token.text.as_str(), ")" | "]" | "}" | "++" | "--")
    {
        return true;
    }
    token.text.chars().next().is_some_and(is_identifier_start)
        && !matches!(
            token.text.as_str(),
            "return" | "throw" | "case" | "delete" | "void" | "typeof" | "instanceof"
                | "in" | "of" | "new" | "yield" | "await" | "else" | "do"
        )
}

fn is_binary_operator(text: &str) -> bool {
    matches!(
        text,
        ">" | "<" | "/" | "*" | "%" | "+" | "-" | "&&" | "||" | "??" | "=="
            | "===" | "!=" | "!==" | "<=" | ">=" | "in" | "instanceof" | "of"
    )
}

fn function_parameter_named(tokens: &[Token], before: usize, name: &str) -> bool {
    for function in (0..before).rev() {
        if !tokens[function].is_code() || tokens[function].text != "function" {
            continue;
        }
        let Some(open) = (function + 1..before).find(|index| tokens[*index].text == "(") else {
            return false;
        };
        let mut depth = 0_usize;
        for index in open..before {
            match tokens[index].text.as_str() {
                "(" => depth += 1,
                ")" => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return (open + 1..index).any(|parameter| tokens[parameter].text == name);
                    }
                }
                _ => {}
            }
        }
        return false;
    }
    false
}

fn has_matching_angle(tokens: &[Token], close: usize) -> bool {
    let mut depth = 1_usize;
    for index in (0..close).rev() {
        if !tokens[index].is_code() {
            continue;
        }
        match tokens[index].text.as_str() {
            ">" => depth += 1,
            "<" => {
                depth -= 1;
                if depth == 0 {
                    return true;
                }
            }
            ";" | "{" | "}" => return false,
            _ => {}
        }
    }
    false
}

fn closes_control_header(tokens: &[Token], close: usize) -> bool {
    let mut depth = 1_usize;
    for index in (0..close).rev() {
        if !tokens[index].is_code() {
            continue;
        }
        match tokens[index].text.as_str() {
            ")" => depth += 1,
            "(" => {
                depth -= 1;
                if depth == 0 {
                    return previous_code_index(tokens, index).is_some_and(|keyword| {
                        matches!(
                            tokens[keyword].text.as_str(),
                            "if" | "for" | "while" | "switch" | "catch" | "with"
                        )
                    });
                }
            }
            ";" | "{" | "}" => return false,
            _ => {}
        }
    }
    false
}

fn inside_for_header(tokens: &[Token], before: usize) -> bool {
    let mut depth = 0_usize;
    for index in (0..before).rev() {
        if !tokens[index].is_code() {
            continue;
        }
        match tokens[index].text.as_str() {
            ")" => depth += 1,
            "(" => {
                if depth == 0 {
                    return previous_code_index(tokens, index)
                        .is_some_and(|keyword| tokens[keyword].text == "for");
                }
                depth -= 1;
            }
            ";" | "{" | "}" if depth == 0 => return false,
            _ => {}
        }
    }
    false
}

pub(crate) fn regex_end(source: &str) -> Option<usize> {
    if !source.starts_with('/') {
        return None;
    }
    let mut escaped = false;
    let mut character_class = false;
    let mut position = 1;
    while position < source.len() {
        let character = source[position..].chars().next()?;
        if matches!(character, '\n' | '\r') {
            return None;
        }
        if escaped {
            escaped = false;
            position += character.len_utf8();
            continue;
        }
        if character == '\\' {
            escaped = true;
            position += 1;
            continue;
        }
        if character == '[' {
            character_class = true;
            position += 1;
            continue;
        }
        if character == ']' {
            character_class = false;
            position += 1;
            continue;
        }
        if character == '/' && !character_class {
            position += 1;
            while position < source.len() {
                let flag = source[position..].chars().next()?;
                if !flag.is_ascii_alphabetic() {
                    break;
                }
                position += flag.len_utf8();
            }
            return Some(position);
        }
        position += character.len_utf8();
    }
    None
}

fn mark_token_spacing(source: &str, tokens: &mut [Token], javascript: bool) {
    let mut position = 0;
    for token in tokens.iter_mut() {
        let Some(relative) = source[position..].find(&token.text) else {
            continue;
        };
        let start = position + relative;
        let space_before = source[..start]
            .chars()
            .next_back()
            .is_some_and(char::is_whitespace);
        position = start + token.text.len();
        let member_key = javascript
            && matches!(
                token.text.as_str(),
                "if" | "elseif" | "for" | "while" | "switch" | "catch" | "case"
                    | "else" | "do" | "try" | "finally" | "break" | "continue" | "with" | "new"
            )
            && source[position..].trim_start().starts_with(':');
        if member_key {
            *token = Token::member(token.text.clone());
        }
        token.space_before = space_before;
    }
    if !javascript {
        return;
    }
    let mut previous_was_dot = false;
    let mut previous_was_numeric = false;
    let mut dot_after_numeric = false;
    let mut newline_since_code = false;
    for token in tokens.iter_mut() {
        if !token.is_code() {
            if token.is_newline() || token.newline_count() > 0 {
                newline_since_code = true;
            }
            continue;
        }
        let text = token.text.clone();
        let member_keyword = matches!(
            text.as_str(),
            "if" | "elseif" | "for" | "while" | "switch" | "catch" | "case"
                | "else" | "do" | "try" | "finally" | "break" | "continue" | "with" | "new"
        );
        if previous_was_dot && member_keyword && !(newline_since_code && dot_after_numeric) {
            *token = Token::member(text.clone());
        }
        if text == "." || text == "?." {
            dot_after_numeric = previous_was_numeric;
        }
        previous_was_dot = text == "." || text == "?.";
        previous_was_numeric = text
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_digit())
            && text
                .chars()
                .all(|character| character.is_ascii_digit() || character == '_');
        newline_since_code = false;
    }
}

fn mark_spaced_javascript_optional_tokens(tokens: &mut [Token]) {
    for index in 0..tokens.len() {
        if tokens[index].text != "?" || !tokens[index].is_code() {
            continue;
        }
        let Some(previous) = previous_code_index(tokens, index) else {
            continue;
        };
        let name = tokens[previous].text.chars().next().is_some_and(is_identifier_start)
            && tokens[previous].text.chars().all(is_identifier_continue);
        let quoted = tokens[previous].text.starts_with(['\"', '\'']);
        if !name && !quoted {
            continue;
        }
        let next = (index + 1..tokens.len()).find(|next| {
            tokens[*next].is_code() && !tokens[*next].text.trim().is_empty()
        });
        if next.is_some_and(|next| matches!(tokens[next].text.as_str(), ":" | "," | ")")) {
            tokens[index].optional = true;
        }
    }
}

fn block_comment_end(source: &str, nested: bool) -> usize {
    if !nested {
        return source
            .find("*/")
            .map(|index| index + 2)
            .unwrap_or(source.len());
    }
    let mut depth = 1;
    let mut position = 2;
    while position < source.len() && depth > 0 {
        let rest = &source[position..];
        if rest.starts_with("/*") {
            depth += 1;
            position += 2;
        } else if rest.starts_with("*/") {
            depth -= 1;
            position += 2;
        } else {
            position += rest.chars().next().expect("nonempty").len_utf8();
        }
    }
    position
}

fn cpp_raw_string_end(source: &str) -> Option<usize> {
    for opening in ["u8R\"", "uR\"", "UR\"", "LR\"", "R\""] {
        let Some(rest) = source.strip_prefix(opening) else {
            continue;
        };
        let mut delimiter_end = 0;
        let mut delimiter_chars = 0;
        let content_start = loop {
            let character = rest[delimiter_end..].chars().next()?;
            if character == '(' {
                break delimiter_end + 1;
            }
            if character.is_whitespace()
                || matches!(character, ')' | '\\')
                || delimiter_chars == 16
            {
                return None;
            }
            delimiter_chars += 1;
            delimiter_end += character.len_utf8();
        };
        let delimiter = &rest[..delimiter_end];
        let mut search = content_start;
        while let Some(relative) = rest[search..].find(')') {
            let close = search + relative;
            let after_close = close + 1;
            if rest[after_close..].starts_with(delimiter) {
                let quote = after_close + delimiter.len();
                if rest[quote..].starts_with('"') {
                    return Some(opening.len() + quote + 1);
                }
            }
            search = after_close;
        }
        return None;
    }
    None
}

fn string_end(source: &str, options: TokenizeOptions) -> Option<usize> {
    let first = source.chars().next()?;
    if first == '`' && !options.backtick_strings {
        return None;
    }
    if first != '"' && first != '\'' && first != '`' {
        return None;
    }
    if options.triple_quotes && source.len() >= 3 {
        let quote = &source[..first.len_utf8()];
        let delimiter = quote.repeat(3);
        if source.starts_with(&delimiter) {
            let start = delimiter.len();
            return Some(
                source[start..]
                    .find(&delimiter)
                    .map(|end| start + end + delimiter.len())
                    .unwrap_or(source.len()),
            );
        }
    }
    Some(delimited_string_end(source, first))
}

fn delimited_string_end(source: &str, delimiter: char) -> usize {
    let mut position = delimiter.len_utf8();
    while position < source.len() {
        let rest = &source[position..];
        let character = rest.chars().next().expect("nonempty");
        if character == '\\' {
            position += character.len_utf8();
            if position < source.len() {
                position += source[position..]
                    .chars()
                    .next()
                    .expect("nonempty")
                    .len_utf8();
            }
            continue;
        }
        position += character.len_utf8();
        if character == delimiter {
            return position;
        }
    }
    source.len()
}

fn is_identifier_start(character: char) -> bool {
    character.is_alphabetic() || character == '_' || character == '$'
}

fn is_identifier_continue(character: char) -> bool {
    character.is_alphanumeric() || character == '_' || character == '$'
}

const OPERATORS: &[&str] = &[
    "<<=", ">>=", "===", "!==", "...", "??=", "||", "&&", "??", "==", "!=", "<=", ">=",
    "->", "=>", "++", "--", "+=", "-=", "*=", "/=", "^=", "&=", "|=", ":=", "::", "**",
    "<<", ">>", "..", "+", "-", "*", "/", "%", "^", "&", "|", "<", ">", "=", "!", "?.", "?",
    ":", ".", ",", ";", "(", ")", "[", "]", "{", "}", "@", "#", "\\", "~",
];
