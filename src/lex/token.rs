use crate::core::token_meta::TokenKind;
use crate::lex::clike::{c_family_digraph_end, cpp_raw_string_end, match_wildcard_type_arguments};
use crate::lex::js::javascript_number_end;
use crate::lex::ruby::{
    ruby_append_regex, ruby_documentation_end, ruby_heredoc_ranges, ruby_interpolation_marker,
    ruby_method_append, ruby_percent_literal_end, ruby_unbalanced_interpolation,
};
use crate::lex::types::{
    Token, TokenizeOptions, is_identifier_continue, is_identifier_start, previous_code_index,
    regex_end,
};

pub fn tokenize_with_options(source: &str, options: TokenizeOptions) -> Vec<Token> {
    let mut tokens = Vec::new();
    tokenize_with_options_impl(source, options, false, &mut tokens);
    tokens
}

pub(crate) fn tokenize_with_options_into(
    source: &str,
    options: TokenizeOptions,
    tokens: &mut Vec<Token>,
) {
    tokenize_with_options_impl(source, options, false, tokens);
}

fn tokenize_with_options_impl(
    source: &str,
    options: TokenizeOptions,
    fragment: bool,
    tokens: &mut Vec<Token>,
) {
    let start_len = tokens.len();
    let mut position = 0;
    let regex_jump_scan =
        options.regex_literals && !options.jsx_regex && has_operator_slash(source);
    let ruby_heredoc_ranges = if options.ruby_regex && ruby_append_regex(source) {
        ruby_heredoc_ranges(source, fragment)
    } else {
        Vec::new()
    };
    let mut ruby_interp_stack: Vec<bool> = Vec::new();
    let mut resume_ruby_dquote = false;
    while position < source.len() {
        let tok_start_pos = position;
        let tok_before_len = tokens.len();
        let rest = &source[position..];
        if resume_ruby_dquote {
            resume_ruby_dquote = false;
            position += scan_ruby_dquote_continuation(rest, tokens, &mut ruby_interp_stack);
            continue;
        }
        let character = rest.chars().next().expect("nonempty remainder");

        if options.ruby_regex
            && let Some(end) = ruby_documentation_end(source, position, !fragment)
        {
            for _ in 0..rest[..end - position].matches('\n').count() {
                tokens.push(Token::newline());
            }
            position = end;
            continue;
        }

        if character == '\n' || character == '\r' {
            if character == '\r' && !rest.starts_with("\r\n") && options.javascript_numbers {
                tokens.push(Token::with_kind("\r", TokenKind::Whitespace));
                position += 1;
                continue;
            }
            let width = if character == '\r' && rest.starts_with("\r\n") {
                2
            } else {
                character.len_utf8()
            };
            tokens.push(Token::with_kind("\n", TokenKind::Newline));
            position += width;
            continue;
        }

        if options.plsql && rest.starts_with("--") {
            let end = rest.find('\n').unwrap_or(rest.len());
            tokens.push(Token::with_kind(&rest[..end], TokenKind::Comment));
            position += end;
            continue;
        }

        if options.jsx_regex
            && character == '/'
            && position > 0
            && source.as_bytes()[position - 1] == b'<'
            && jsx_closing_tag_end(rest).is_some()
        {
            tokens.push(Token::new("/"));
            position += 1;
            continue;
        }

        if options.c_comments && rest.starts_with("//") {
            if options.jsx_regex {
                let line_end = rest.find('\n').unwrap_or(rest.len());
                if let Some(close) = jsx_closing_tag_offset(&rest[..line_end]) {
                    tokens.push(Token::with_kind(&rest[..close], TokenKind::Comment));
                    position += close;
                    continue;
                }
            }
            let end = if options.c_family {
                let bytes = rest.as_bytes();
                let mut i = 2;
                while i < bytes.len() {
                    if bytes[i] == b'\\' && i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                        i += 2;
                        continue;
                    }
                    if bytes[i] == b'\n' {
                        break;
                    }
                    i += 1;
                }
                i
            } else if options.javascript_numbers {
                rest.find(['\r', '\n', '\u{2028}', '\u{2029}'])
                    .unwrap_or(rest.len())
            } else {
                rest.find('\n').unwrap_or(rest.len())
            };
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

        if options.javascript_numbers && character == '#' {
            let mut end = position + 1;
            if source[end..]
                .chars()
                .next()
                .is_some_and(is_identifier_start)
            {
                while end < source.len() {
                    let next = source[end..].chars().next().expect("nonempty remainder");
                    if !is_identifier_continue(next) {
                        break;
                    }
                    end += next.len_utf8();
                }
                tokens.push(Token::new(&source[position..end]));
                position = end;
                continue;
            }
        }

        if options.macros && character == '#' {
            let mut end = 0;
            for (index, next) in rest.char_indices() {
                if next == '\n' {
                    let continued = rest[..index].ends_with('\\');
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

        if options.plsql
            && let Some(end) = plsql_alternative_quote_end(rest)
        {
            tokens.push(Token::new(&rest[..end]));
            position += end;
            continue;
        }

        if options.cpp_raw_strings
            && let Some(end) = cpp_raw_string_end(rest)
        {
            tokens.push(Token::new(&rest[..end]));
            position += end;
            continue;
        }

        if options.ruby_regex
            && character == '%'
            && let Some(end) = ruby_percent_literal_end(source, position)
        {
            tokens.push(Token::new(&source[position..end]));
            position = end;
            continue;
        }

        if options.plain_templates
            && character == '`'
            && let Some(end) = delimited_string_end(rest, '`')
            && end > 1
        {
            tokens.push(Token::new("`"));
            tokens.push(Token::new(&rest[..end]));
            tokens.push(Token::new("`"));
            position += end;
            continue;
        }

        if options.regex_literals && character == '/' {
            let in_ruby_heredoc = ruby_heredoc_ranges
                .iter()
                .any(|(start, end)| position >= *start && position < *end);
            let allowed = !in_ruby_heredoc
                && (regex_allowed(tokens, options.jsx_regex, options.ruby_regex)
                    || (regex_jump_scan && after_jump_statement(tokens)));
            if allowed && let Some(end) = regex_end(rest) {
                if options.jsx_regex && jsx_closing_tag_offset(&rest[..end]).is_some() {
                    tokens.push(Token::new("/"));
                    position += 1;
                    continue;
                }
                if options.ruby_regex && ruby_unbalanced_interpolation(&rest[..end]) {
                    tokens.push(Token::new("/"));
                    position += 1;
                    continue;
                }
                tokens.push(Token::with_kind(&rest[..end], TokenKind::Regex));
                position += end;
                continue;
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
            position += emit_string_token(
                source,
                tok_start_pos,
                rest,
                end,
                character,
                options.ruby_interpolation,
                tokens,
                &mut ruby_interp_stack,
            );
            continue;
        }

        if options.cpp_raw_strings
            && character == '.'
            && rest.as_bytes().get(1).is_some_and(u8::is_ascii_digit)
        {
            let end = scan_cpp_float_tail(rest.as_bytes(), 1);
            tokens.push(Token::new(&rest[..end]));
            position += end;
            continue;
        }

        if character.is_ascii_digit() {
            let end = if options.cpp_raw_strings {
                scan_cpp_number_end(rest)
            } else if options.javascript_numbers {
                let mut end = javascript_number_end(rest);
                while let Some(next) = rest[end..].chars().next() {
                    if !is_identifier_continue(next) {
                        break;
                    }
                    end += next.len_utf8();
                }
                end
            } else if options.ruby_regex {
                rest.char_indices()
                    .find_map(|(index, next)| {
                        (!(next.is_alphanumeric() || matches!(next, '_' | '\''))).then_some(index)
                    })
                    .unwrap_or(rest.len())
            } else {
                rest.char_indices()
                    .find_map(|(index, next)| {
                        (!(next.is_ascii_alphanumeric()
                            || matches!(next, '_' | '\'')
                            || (!options.plsql && next == '.')))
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

        if options.wildcard_type_arguments
            && character == '<'
            && let Some(end) = match_wildcard_type_arguments(rest)
        {
            tokens.push(Token::new(&rest[..end]));
            position += end;
            continue;
        }

        if options.c_family
            && let Some(end) = c_family_digraph_end(rest)
        {
            tokens.push(Token::new(&rest[..end]));
            position += end;
            continue;
        }

        let operator = OPERATORS
            .iter()
            .find(|operator| {
                let text = **operator;
                rest.starts_with(text)
                    && (options.collapse_shift_operators || (text != "<<" && text != ">>"))
                    && (!(options.plsql || options.javascript_numbers) || text != "..")
                    && !(text == "?." && rest.as_bytes().get(2).is_some_and(u8::is_ascii_digit))
            })
            .copied()
            .unwrap_or_else(|| &rest[..character.len_utf8()]);
        let mut tok = Token::new(operator);
        if options.ruby_interpolation {
            tok.space_before = tok_start_pos > 0
                && source[..tok_start_pos]
                    .chars()
                    .next_back()
                    .is_some_and(char::is_whitespace);
            if operator == "{" {
                ruby_interp_stack.push(false);
            } else if operator == "}" && ruby_interp_stack.pop() == Some(true) {
                resume_ruby_dquote = true;
            }
        }
        tokens.push(tok);
        position += operator.len();
        let _ = tok_before_len;
    }
    if options.ruby_interpolation {
        propagate_inline_spacing(&mut tokens[start_len..]);
    } else {
        mark_token_spacing(source, &mut tokens[start_len..], options.javascript_numbers);
    }
}

fn has_space_before(source: &str, pos: usize) -> bool {
    pos > 0
        && source[..pos]
            .chars()
            .next_back()
            .is_some_and(char::is_whitespace)
}

fn scan_ruby_dquote_continuation(
    rest: &str,
    tokens: &mut Vec<Token>,
    ruby_interp_stack: &mut Vec<bool>,
) -> usize {
    let Some(rel_end) = delimited_string_body_end(rest, '"') else {
        tokens.push(Token::new("\""));
        return 0;
    };
    let slice = &rest[..rel_end];
    if let Some(marker) = ruby_interpolation_marker(slice, 0) {
        let mut prefix = String::with_capacity(marker + 2);
        prefix.push('"');
        prefix.push_str(&slice[..marker]);
        prefix.push('"');
        tokens.push(Token::new(prefix));
        tokens.push(Token::new("${"));
        ruby_interp_stack.push(true);
        return marker + 2;
    }
    let mut text = String::with_capacity(rel_end + 1);
    text.push('"');
    text.push_str(slice);
    tokens.push(Token::new(text));
    rel_end
}

#[allow(clippy::too_many_arguments)]
fn emit_string_token(
    source: &str,
    tok_start_pos: usize,
    rest: &str,
    end: usize,
    character: char,
    ruby_interpolation: bool,
    tokens: &mut Vec<Token>,
    ruby_interp_stack: &mut Vec<bool>,
) -> usize {
    if ruby_interpolation
        && character == '"'
        && let Some(marker) = ruby_interpolation_marker(&rest[..end], 0)
    {
        let mut prefix = String::with_capacity(marker + 1);
        prefix.push_str(&rest[..marker]);
        prefix.push('"');
        let mut prefix_token = Token::new(prefix);
        prefix_token.space_before = has_space_before(source, tok_start_pos);
        tokens.push(prefix_token);
        tokens.push(Token::new("${"));
        ruby_interp_stack.push(true);
        return marker + 2;
    }
    let mut tok = Token::new(&rest[..end]);
    if ruby_interpolation {
        tok.space_before = has_space_before(source, tok_start_pos);
    }
    tokens.push(tok);
    end
}

fn scan_cpp_float_tail(bytes: &[u8], mut end: usize) -> usize {
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
    }
    if end < bytes.len() && matches!(bytes[end], b'e' | b'E') {
        let e_pos = end;
        end += 1;
        if end < bytes.len() && matches!(bytes[end], b'+' | b'-') {
            end += 1;
        }
        if end < bytes.len() && bytes[end].is_ascii_digit() {
            while end < bytes.len() && bytes[end].is_ascii_digit() {
                end += 1;
            }
        } else {
            end = e_pos;
        }
    }
    end
}

fn scan_cpp_number_end(rest: &str) -> usize {
    let bytes = rest.as_bytes();
    let mut end = 0;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
    }
    if end < bytes.len() && bytes[end] == b'.' {
        return scan_cpp_float_tail(bytes, end + 1);
    }
    rest.char_indices()
        .find_map(|(index, next)| {
            (!(next.is_ascii_alphanumeric() || matches!(next, '_' | '\''))).then_some(index)
        })
        .unwrap_or(rest.len())
}

fn propagate_inline_spacing(tokens: &mut [Token]) {
    let mut prev_ws = false;
    for token in tokens {
        if token.is_whitespace() || token.is_newline() {
            prev_ws = true;
        } else {
            if prev_ws {
                token.space_before = true;
            }
            prev_ws = false;
        }
    }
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
    if let Some(stripped) = rest.strip_prefix("/*") {
        return Some(position + 2 + stripped.find("*/")? + 2);
    }
    if let Some(stripped) = rest.strip_prefix("//") {
        for (offset, character) in stripped.char_indices() {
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

fn jsx_closing_tag_end(rest: &str) -> Option<usize> {
    let after = rest.strip_prefix('/')?;
    if after.starts_with('>') {
        return Some(2);
    }
    let mut characters = after.chars();
    if !characters
        .next()
        .is_some_and(|character| character.is_alphabetic() || matches!(character, '_' | '$'))
    {
        return None;
    }
    for (index, character) in after.char_indices() {
        match character {
            '>' => return Some(index + 2),
            '/' | '=' | '\'' | '"' | '`' | '{' | '}' => return None,
            character
                if character.is_alphanumeric()
                    || character.is_whitespace()
                    || matches!(character, '_' | '$' | '.' | ':' | '-') => {}
            _ => return None,
        }
    }
    None
}

fn jsx_closing_tag_offset(text: &str) -> Option<usize> {
    let mut offset = 0;
    while let Some(relative) = text[offset..].find("</") {
        let start = offset + relative;
        if jsx_closing_tag_end(&text[start + 1..]).is_some() {
            return Some(start);
        }
        offset = start + 2;
    }
    None
}

fn regex_allowed(tokens: &[Token], jsx: bool, ruby: bool) -> bool {
    let Some((previous_index, previous)) = tokens.iter().enumerate().rev().find(|(_, token)| {
        token.is_code() && !token.text.trim().is_empty() && token.text != "\u{feff}"
    }) else {
        return true;
    };
    let previous_previous = previous_code_index(tokens, previous_index);
    let text = previous.text.as_str();
    if text.starts_with('#') && text.len() > 1 {
        return false;
    }
    if text == "/" {
        return previous_previous.is_some_and(|index| {
            (is_operand_end(&tokens[index])
                && !matches!(
                    tokens[index].text.as_str(),
                    "await" | "default" | "extends" | "yield"
                ))
                || (tokens[index].text == ">" && has_matching_angle(tokens, index))
        });
    }
    if ruby
        && text == "<"
        && previous_previous.is_some_and(|index| tokens[index].text == "<")
        && ruby_method_append(tokens, previous_previous.expect("Ruby shift"))
    {
        return false;
    }
    if previous_previous.is_some_and(|index| tokens[index].text == "/") {
        return false;
    }
    if previous.kind == TokenKind::Regex
        || text.starts_with('"')
        || text.starts_with('\'')
        || text.starts_with('`')
        || text
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_digit())
        || (text.starts_with('.')
            && text
                .chars()
                .nth(1)
                .is_some_and(|character| character.is_ascii_digit()))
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
            && !dot_ends_number_before_newline(tokens, index, previous_index)
    }) {
        return false;
    }
    if text.chars().next().is_some_and(is_identifier_start) {
        if ruby
            && matches!(
                text,
                "if" | "unless"
                    | "while"
                    | "until"
                    | "for"
                    | "case"
                    | "when"
                    | "and"
                    | "or"
                    | "not"
                    | "then"
                    | "else"
                    | "elsif"
                    | "do"
                    | "begin"
                    | "ensure"
                    | "in"
            )
        {
            return true;
        }
        if text == "in" {
            return true;
        }
        if text == "of" {
            return inside_for_header(tokens, previous_index);
        }
        if member_access_before(tokens, previous_index)
            || unicode_identifier_suffix(tokens, previous_index)
        {
            return false;
        }
        if text == "yield" {
            let generator_scope = inside_generator(tokens, previous_index);
            if !generator_scope && function_parameter_named(tokens, previous_index, text) {
                return false;
            }
            let delegated = previous_previous.is_some_and(|star| {
                tokens[star].text == "*"
                    && previous_code_index(tokens, star)
                        .is_some_and(|before| tokens[before].text == "yield")
            });
            if delegated && generator_scope {
                return true;
            }
            let type_close = previous_previous.is_some_and(|index| {
                tokens[index].text == ">" && has_matching_angle(tokens, index)
            });
            return !previous_previous
                .is_some_and(|index| is_binary_operator(&tokens[index].text) && !type_close);
        }
        if text == "await" {
            if function_parameter_named(tokens, previous_index, text) {
                return false;
            }
            return async_context(tokens, previous_index);
        }
        return matches!(
            text,
            "return"
                | "throw"
                | "case"
                | "delete"
                | "void"
                | "typeof"
                | "instanceof"
                | "new"
                | "else"
                | "do"
        );
    }
    true
}

fn dot_ends_number_before_newline(tokens: &[Token], dot: usize, next_code: usize) -> bool {
    if tokens[dot].text != "." {
        return false;
    }
    let has_nl = tokens[dot + 1..next_code]
        .iter()
        .any(|t| t.is_newline() || t.text.contains('\n'));
    if !has_nl {
        return false;
    }
    previous_code_index(tokens, dot).is_some_and(|num| {
        let s = tokens[num].text.as_str();
        s.chars().next().is_some_and(|c| c.is_ascii_digit())
            && s.chars().all(|c| c.is_ascii_digit() || c == '_')
    })
}

fn member_access_before(tokens: &[Token], before: usize) -> bool {
    previous_code_index(tokens, before).is_some_and(|previous| {
        matches!(tokens[previous].text.as_str(), "." | "?." | "#")
            && !dot_ends_number_before_newline(tokens, previous, before)
    })
}

fn unicode_identifier_suffix(tokens: &[Token], before: usize) -> bool {
    let Some(close) = previous_code_index(tokens, before) else {
        return false;
    };
    if tokens[close].text == "}" {
        let Some(digits) = previous_code_index(tokens, close) else {
            return false;
        };
        if !is_hex_token(&tokens[digits]) {
            return false;
        }
        let Some(open) = previous_code_index(tokens, digits) else {
            return false;
        };
        if tokens[open].text != "{" {
            return false;
        }
        let Some(u) = previous_code_index(tokens, open) else {
            return false;
        };
        if tokens[u].text != "u" {
            return false;
        }
        return previous_code_index(tokens, u).is_some_and(|slash| tokens[slash].text == "\\");
    }
    if !is_hex_token(&tokens[close]) {
        return false;
    }
    let Some(u) = previous_code_index(tokens, close) else {
        return false;
    };
    if tokens[u].text != "u" {
        return false;
    }
    previous_code_index(tokens, u).is_some_and(|slash| tokens[slash].text == "\\")
}

fn is_hex_token(token: &Token) -> bool {
    !token.text.is_empty()
        && token
            .text
            .chars()
            .all(|character| character.is_ascii_hexdigit())
}

fn async_context(tokens: &[Token], before: usize) -> bool {
    for index in (0..before).rev() {
        if !tokens[index].is_code() {
            continue;
        }
        match tokens[index].text.as_str() {
            "function" => {
                return previous_code_index(tokens, index)
                    .is_some_and(|previous| tokens[previous].text == "async");
            }
            "=>" => {
                let mut cursor = index;
                for _ in 0..32 {
                    let Some(previous) = previous_code_index(tokens, cursor) else {
                        return false;
                    };
                    if tokens[previous].text == "async" {
                        return true;
                    }
                    if matches!(tokens[previous].text.as_str(), ";" | "{" | "}") {
                        return false;
                    }
                    cursor = previous;
                }
                return false;
            }
            _ => {}
        }
    }
    false
}

fn is_operand_end(token: &Token) -> bool {
    if token.text.starts_with('#') && token.text.len() > 1 {
        return true;
    }
    if token.kind == TokenKind::Regex
        || token.text.starts_with('"')
        || token.text.starts_with('\'')
        || token.text.starts_with('`')
        || token
            .text
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_digit())
        || matches!(token.text.as_str(), ")" | "]" | "}" | "++" | "--")
    {
        return true;
    }
    token.text.chars().next().is_some_and(is_identifier_start)
        && !matches!(
            token.text.as_str(),
            "return"
                | "throw"
                | "case"
                | "delete"
                | "void"
                | "typeof"
                | "instanceof"
                | "in"
                | "of"
                | "new"
                | "yield"
                | "await"
                | "else"
                | "do"
        )
}

fn is_binary_operator(text: &str) -> bool {
    matches!(
        text,
        ">" | "<"
            | "/"
            | "*"
            | "%"
            | "+"
            | "-"
            | "&&"
            | "||"
            | "??"
            | "=="
            | "==="
            | "!="
            | "!=="
            | "<="
            | ">="
            | "in"
            | "instanceof"
            | "of"
    )
}

#[derive(Clone, Copy)]
struct FunctionScopePending {
    generator: bool,
    parameters: bool,
    parameter_depth: i64,
    await_body: bool,
}

#[derive(Default)]
struct GeneratorScope {
    depth: i64,
    braces: Vec<bool>,
    arrows: Vec<i64>,
    pending: Option<FunctionScopePending>,
}

impl GeneratorScope {
    fn read(&mut self, tokens: &[Token], index: usize) {
        let text = tokens[index].text.as_str();
        if text == "function" {
            self.pending = Some(FunctionScopePending {
                generator: false,
                parameters: false,
                parameter_depth: 0,
                await_body: false,
            });
            return;
        }
        if let Some(mut pending) = self.pending {
            if pending.await_body && text == "{" {
                self.braces.push(pending.generator);
                self.depth += 1;
                self.pending = None;
                return;
            }
            if pending.await_body && text == "=>" {
                self.pending = None;
                self.arrows.push(self.depth);
                return;
            }
            if pending.parameters && text == "=>" {
                return;
            }
            if !pending.parameters && !pending.await_body && text == "*" {
                pending.generator = true;
                self.pending = Some(pending);
                return;
            }
            if !pending.parameters && !pending.await_body && text == "(" {
                pending.parameters = true;
                pending.parameter_depth = self.depth + 1;
                self.pending = Some(pending);
                self.depth += 1;
                return;
            }
            if pending.parameters && text == ")" && self.depth == pending.parameter_depth {
                pending.parameters = false;
                pending.await_body = true;
                self.pending = Some(pending);
                self.depth -= 1;
                self.end_arrows(self.depth + 1);
                return;
            }
            if text == ";" {
                self.pending = None;
                self.end_arrows(self.depth);
                return;
            }
        }
        match text {
            "(" => {
                let control = previous_code_index(tokens, index).is_some_and(|previous| {
                    matches!(
                        tokens[previous].text.as_str(),
                        "if" | "for" | "while" | "switch" | "catch" | "with"
                    )
                });
                if control {
                    self.end_arrows(self.depth);
                }
                if self.pending.is_none() && method_parameters(tokens, index) {
                    self.pending = Some(FunctionScopePending {
                        generator: false,
                        parameters: true,
                        parameter_depth: self.depth + 1,
                        await_body: false,
                    });
                }
                self.depth += 1;
            }
            "[" => self.depth += 1,
            "{" => {
                let inherited = self.in_generator();
                self.braces.push(inherited);
                self.depth += 1;
            }
            ")" | "]" => {
                self.depth = (self.depth - 1).max(0);
                self.end_arrows(self.depth + 1);
            }
            "}" => {
                self.depth = (self.depth - 1).max(0);
                self.braces.pop();
                self.end_arrows(self.depth + 1);
            }
            "," | ";" => self.end_arrows(self.depth),
            "=>" => self.arrows.push(self.depth),
            _ => {}
        }
    }

    fn end_arrows(&mut self, depth: i64) {
        while self.arrows.last().is_some_and(|arrow| *arrow >= depth) {
            self.arrows.pop();
        }
    }

    fn in_generator(&self) -> bool {
        self.braces.last().copied().unwrap_or(false) && self.arrows.is_empty()
    }
}

fn inside_generator(tokens: &[Token], before: usize) -> bool {
    let mut scope = GeneratorScope::default();
    for index in 0..before {
        if tokens[index].is_code() && !tokens[index].text.trim().is_empty() {
            scope.read(tokens, index);
        }
    }
    scope.in_generator()
}

fn method_parameters(tokens: &[Token], open: usize) -> bool {
    let Some(name) = previous_code_index(tokens, open) else {
        return false;
    };
    let text = tokens[name].text.as_str();
    if matches!(
        text,
        "if" | "for"
            | "while"
            | "switch"
            | "catch"
            | "with"
            | "function"
            | "return"
            | "typeof"
            | "new"
            | "await"
            | "yield"
            | "else"
            | "do"
    ) {
        return false;
    }
    if !text.chars().next().is_some_and(|character| {
        character.is_alphabetic() || matches!(character, '_' | '$' | '\'' | '"')
    }) {
        return false;
    }
    previous_code_index(tokens, name)
        .is_some_and(|before| matches!(tokens[before].text.as_str(), "{" | "," | ";"))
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
    let (matched, used_advanced) = read_type_arguments_tokens(tokens, close, true);
    if matched || !used_advanced {
        return matched;
    }
    read_type_arguments_tokens(tokens, close, false).0
}

fn read_type_arguments_tokens(
    tokens: &[Token],
    close: usize,
    track_templates: bool,
) -> (bool, bool) {
    let mut angles: usize = 1;
    let mut group_depth: usize = 0;
    let mut conditional_types: usize = 0;
    let mut type_parameter_depths: Vec<usize> = Vec::new();
    let mut requires_assertion = false;

    let mut idx = close;
    while idx > 0 {
        idx -= 1;
        if !tokens[idx].is_code() {
            continue;
        }
        let text = tokens[idx].text.as_str();
        if text == "`" {
            // Skip backwards to matching template opening backtick (handling nested `${...}` templates).
            if let Some(open_bt) = find_matching_template_backtick_rev(tokens, idx, track_templates)
            {
                if track_templates && open_bt.1 {
                    requires_assertion = true;
                }
                idx = open_bt.0;
                continue;
            } else {
                break;
            }
        }
        match text {
            ")" | "]" | "}" => {
                group_depth += 1;
            }
            "(" | "[" | "{" | "${" => {
                if group_depth == 0 {
                    break;
                }
                group_depth -= 1;
            }
            _ if group_depth > 0 => {}
            "=>" => {
                if track_templates && !type_parameter_depths.contains(&(angles + 1)) {
                    type_parameter_depths.push(angles + 1);
                }
            }
            ">" => {
                angles += 1;
            }
            "<" => {
                type_parameter_depths.retain(|&d| d != angles);
                angles -= 1;
                if angles == 0 {
                    let matched = conditional_types == 0
                        && (!requires_assertion || starts_asserted_type_tokens(tokens, idx));
                    return (matched, requires_assertion);
                }
            }
            "=" if type_parameter_depths.contains(&angles) => {
                requires_assertion = true;
            }
            ";" | "=" | "+" | "*" | "/" | "%" | "!" | "^" | "~" | "&&" | "||" | "??" | "?." => {
                break;
            }
            "?" => {
                conditional_types += 1;
            }
            "extends" if conditional_types > 0 => {
                conditional_types -= 1;
            }
            _ => {}
        }
    }
    (false, requires_assertion)
}

/// Finds the opening backtick matching `tokens[close_bt] == "`"`.
/// Returns `Some((open_index, crossed_nested_template))`.
fn find_matching_template_backtick_rev(
    tokens: &[Token],
    close_bt: usize,
    track_nested: bool,
) -> Option<(usize, bool)> {
    let mut brace_depth: usize = 0;
    let mut nested = false;
    let mut idx = close_bt;
    while idx > 0 {
        idx -= 1;
        if !tokens[idx].is_code() {
            continue;
        }
        let text = tokens[idx].text.as_str();
        if text == "}" {
            brace_depth += 1;
        } else if text == "${" {
            brace_depth = brace_depth.saturating_sub(1);
        } else if text == "`" {
            if brace_depth == 0 {
                return Some((idx, nested));
            }
        } else if brace_depth > 0 && text.contains('`') {
            // Opaque interpolation token containing a nested template literal (e.g. `` `?${x}` ``).
            nested = true;
            if !track_nested {
                // Without nested-template tracking, Python's raw `_quoted_start` stops at the
                // inner backtick and exposes operators (`?`, `=`, `(`, `)`, etc.) inside the
                // interpolation; reject if it contains non-type syntax.
                let has_non_type = text.contains('?')
                    || text.contains('=')
                    || text.contains(';')
                    || text.contains('(')
                    || text.contains(')')
                    || text.contains('!')
                    || text.contains("&&")
                    || text.contains("||");
                if has_non_type {
                    return None;
                }
            }
        }
    }
    None
}

fn starts_asserted_type_tokens(tokens: &[Token], opener: usize) -> bool {
    let Some(mut end) = previous_code_index(tokens, opener) else {
        return false;
    };
    if tokens[end + 1..opener]
        .iter()
        .any(|t| t.is_newline() || t.text.contains('\n'))
    {
        return false;
    }
    let mut type_name = String::new();
    loop {
        let word = tokens[end].text.as_str();
        if !word.chars().next().is_some_and(is_identifier_start) {
            return false;
        }
        if type_name.is_empty() {
            type_name = word.to_owned();
        }
        let Some(before) = previous_code_index(tokens, end) else {
            return false;
        };
        if tokens[before].text != "." {
            end = before;
            break;
        }
        let Some(prev_seg) = previous_code_index(tokens, before) else {
            return false;
        };
        end = prev_seg;
    }
    let operator = tokens[end].text.as_str();
    let non_generic = matches!(
        type_name.as_str(),
        "any"
            | "unknown"
            | "never"
            | "number"
            | "bigint"
            | "boolean"
            | "string"
            | "symbol"
            | "object"
            | "void"
            | "undefined"
            | "null"
            | "this"
            | "true"
            | "false"
    );
    let receiver_ok = previous_code_index(tokens, end)
        .is_none_or(|r| !matches!(tokens[r].text.as_str(), "." | "#"));
    matches!(operator, "as" | "satisfies") && !non_generic && receiver_ok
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
                        !tokens[keyword].member_name
                            && !member_access_before(tokens, keyword)
                            && matches!(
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
                    return previous_code_index(tokens, index).is_some_and(|keyword| {
                        if tokens[keyword].text == "for" {
                            return true;
                        }
                        tokens[keyword].text == "await"
                            && previous_code_index(tokens, keyword)
                                .is_some_and(|before| tokens[before].text == "for")
                    });
                }
                depth -= 1;
            }
            ";" | "{" | "}" if depth == 0 => return false,
            _ => {}
        }
    }
    false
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
                "if" | "elseif"
                    | "for"
                    | "while"
                    | "switch"
                    | "catch"
                    | "case"
                    | "else"
                    | "do"
                    | "try"
                    | "finally"
                    | "break"
                    | "continue"
                    | "with"
                    | "new"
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
            "if" | "elseif"
                | "for"
                | "while"
                | "switch"
                | "catch"
                | "case"
                | "else"
                | "do"
                | "try"
                | "finally"
                | "break"
                | "continue"
                | "with"
                | "new"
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

fn plsql_alternative_quote_end(source: &str) -> Option<usize> {
    let bytes = source.as_bytes();
    let mut prefix = usize::from(matches!(bytes.first().copied(), Some(b'n' | b'N')));
    if !matches!(bytes.get(prefix).copied(), Some(b'q' | b'Q')) {
        return None;
    }
    prefix += 1;
    if bytes.get(prefix).copied() != Some(b'\'') {
        return None;
    }
    let opening = prefix + 1;
    let first = source[opening..].chars().next()?;
    if first.is_whitespace() {
        return None;
    }
    let (body_start, closing) = match first {
        '[' => (opening + 1, "]'"),
        '{' => (opening + 1, "}'"),
        '(' => (opening + 1, ")'"),
        '<' => (opening + 1, ">'"),
        _ => {
            let body_start = opening + first.len_utf8();
            let mut search = body_start;
            while let Some(relative) = source[search..].find(first) {
                let close = search + relative;
                let after = close + first.len_utf8();
                if source[after..].starts_with('\'') {
                    return Some(after + 1);
                }
                search = after;
            }
            return None;
        }
    };
    let relative = source[body_start..].find(closing)?;
    Some(body_start + relative + closing.len())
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
            if let Some(end) = source[start..].find(&delimiter) {
                return Some(start + end + delimiter.len());
            }
        }
    }
    delimited_string_end(source, first)
}

fn delimited_string_end(source: &str, delimiter: char) -> Option<usize> {
    let body = delimited_string_body_end(&source[delimiter.len_utf8()..], delimiter)?;
    Some(delimiter.len_utf8() + body)
}

fn delimited_string_body_end(source: &str, delimiter: char) -> Option<usize> {
    let mut position = 0_usize;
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
            return Some(position);
        }
    }
    None
}

const OPERATORS: &[&str] = &[
    "<<=", ">>=", "===", "!==", "...", "??=", "||", "&&", "??", "==", "!=", "<=", ">=", "->", "=>",
    "++", "--", "+=", "-=", "*=", "/=", "^=", "&=", "|=", ":=", "::", "**", "<<", ">>", "..", "+",
    "-", "*", "/", "%", "^", "&", "|", "<", ">", "=", "!", "?.", "?", ":", ".", ",", ";", "(", ")",
    "[", "]", "{", "}", "@", "#", "\\", "~",
];
