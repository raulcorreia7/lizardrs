use crate::domain::context::{AnalysisContext, TokenHook};
use crate::domain::lang::ReaderSpec;
use crate::domain::lang::common::merge_suffixes;
use crate::lex::{Token, TokenKind, TokenizeOptions, tokenize_with_options};
use std::sync::{Arc, Mutex};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["swift"],
    language_names: &["swift"],
    conditions: &[
        "if", "for", "while", "catch", "guard", "&&", "||", "case", "?",
    ],
    tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

fn tokenize(source: &str) -> Vec<Token> {
    let mut tokens = merge_suffixes(split_swift_dot_dot(lex_swift(source)), &["?", "!"]);
    for index in 0..tokens.len() {
        if tokens[index].text != "?" || tokens[index].space_before || index == 0 {
            continue;
        }
        let follows_closed_comment =
            tokens[index - 1].is_comment() && tokens[index - 1].text.ends_with("*/");
        if !follows_closed_comment {
            tokens[index].optional = true;
        }
    }
    preprocess_swift(tokens)
}

fn lex_swift(source: &str) -> Vec<Token> {
    let mut result = Vec::new();
    let mut position = 0;
    let mut segment_start = 0;
    while position < source.len() {
        if let Some(scan) = scan_swift_string(source, position) {
            flush_swift_code(source, segment_start, position, &mut result);
            result.extend(scan.tokens);
            position = scan.end;
            segment_start = position;
            continue;
        }
        let rest = &source[position..];
        if rest.starts_with('#')
            && let Some(end) = swift_directive_or_macro_end(source, position)
        {
            flush_swift_code(source, segment_start, position, &mut result);
            result.push(Token::new(&source[position..end]));
            position = end;
            segment_start = position;
            continue;
        }
        if rest.starts_with("//") {
            flush_swift_code(source, segment_start, position, &mut result);
            let end = rest.find(['\r', '\n']).unwrap_or(rest.len());
            result.push(Token::with_kind(&rest[..end], TokenKind::Comment));
            position += end;
            segment_start = position;
            continue;
        }
        if rest.starts_with("/*") {
            flush_swift_code(source, segment_start, position, &mut result);
            let end = swift_block_comment_end(source, position);
            result.push(Token::with_kind(&source[position..end], TokenKind::Comment));
            position = end;
            segment_start = position;
            continue;
        }
        let character = rest.chars().next().expect("nonempty remainder");
        position += character.len_utf8();
    }
    flush_swift_code(source, segment_start, source.len(), &mut result);
    result
}

fn flush_swift_code(source: &str, start: usize, end: usize, output: &mut Vec<Token>) {
    crate::domain::lang::script::python::flush_code_with_tokenizer(
        source,
        start,
        end,
        output,
        |segment| {
            tokenize_with_options(
                segment,
                TokenizeOptions {
                    nested_comments: true,
                    backtick_strings: true,
                    macros: false,
                    ..TokenizeOptions::default()
                },
            )
        },
    );
}

fn swift_directive_or_macro_end(source: &str, position: usize) -> Option<usize> {
    let rest = &source[position..];
    let mut end = 1;
    while end < rest.len()
        && (rest.as_bytes()[end].is_ascii_alphanumeric() || rest.as_bytes()[end] == b'_')
    {
        end += 1;
    }
    if end == 1 {
        return None;
    }
    let word = &rest[1..end];
    if matches!(
        word,
        "if" | "elseif" | "else" | "endif" | "sourceLocation" | "warning" | "error"
    ) {
        return Some(position + rest.find(['\r', '\n']).unwrap_or(rest.len()));
    }
    Some(position + end)
}

struct SwiftStringScan {
    end: usize,
    tokens: Vec<Token>,
}

fn scan_swift_string(source: &str, mut position: usize) -> Option<SwiftStringScan> {
    let mut hashes = 0;
    while source[position..].starts_with('#') {
        hashes += 1;
        position += 1;
    }
    if !source[position..].starts_with('"') {
        return None;
    }
    let delimiter = if source[position..].starts_with("\"\"\"") {
        "\"\"\""
    } else {
        "\""
    };
    let close = format!("{delimiter}{}", "#".repeat(hashes));
    let escape = format!("\\{}", "#".repeat(hashes));
    let start = position - hashes;
    let mut cursor = position + delimiter.len();
    let mut interpolations = Vec::new();
    while cursor < source.len() {
        if source[cursor..].starts_with(&close) {
            let end = cursor + close.len();
            return Some(SwiftStringScan {
                end,
                tokens: swift_string_tokens(source, start, end, &interpolations),
            });
        }
        if source[cursor..].starts_with(&escape) {
            cursor += escape.len();
            if cursor < source.len() && source[cursor..].starts_with('(') {
                let code_start = cursor;
                let code_end = scan_swift_interpolation(source, cursor, delimiter.len() == 3)?;
                interpolations.push((code_start, code_end));
                cursor = code_end;
            } else if cursor < source.len() {
                let character = source[cursor..].chars().next()?;
                cursor += character.len_utf8();
            }
            continue;
        }
        let character = source[cursor..].chars().next()?;
        if character == '\n' && delimiter.len() == 1 {
            return None;
        }
        cursor += character.len_utf8();
    }
    None
}

fn scan_swift_interpolation(source: &str, mut position: usize, multiline: bool) -> Option<usize> {
    let mut depth = 0_usize;
    while position < source.len() {
        let rest = &source[position..];
        if rest.starts_with("//") {
            position += rest.find(['\r', '\n']).unwrap_or(rest.len());
            continue;
        }
        if rest.starts_with("/*") {
            position = swift_block_comment_end(source, position);
            continue;
        }
        if let Some(scan) = scan_swift_string(source, position) {
            position = scan.end;
            continue;
        }
        let character = rest.chars().next()?;
        match character {
            '(' => depth += 1,
            ')' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(position + 1);
                }
            }
            '\n' if !multiline => return None,
            _ => {}
        }
        position += character.len_utf8();
    }
    None
}

fn swift_block_comment_end(source: &str, start: usize) -> usize {
    let mut position = start;
    let mut depth = 0_usize;
    while position < source.len() {
        let rest = &source[position..];
        if rest.starts_with("/*") {
            depth += 1;
            position += 2;
        } else if rest.starts_with("*/") {
            depth = depth.saturating_sub(1);
            position += 2;
            if depth == 0 {
                return position;
            }
        } else {
            let character = rest.chars().next().expect("nonempty remainder");
            position += character.len_utf8();
        }
    }
    source.len()
}

fn swift_string_tokens(
    source: &str,
    start: usize,
    end: usize,
    interpolations: &[(usize, usize)],
) -> Vec<Token> {
    if interpolations.is_empty() {
        let mut token = Token::new(&source[start..end]);
        token.in_string = true;
        return vec![token];
    }
    let mut result = Vec::new();
    let mut literal_start = start;
    for &(code_start, code_end) in interpolations {
        if literal_start < code_start {
            let mut token = Token::new(&source[literal_start..code_start]);
            token.in_string = true;
            result.push(token);
        }
        result.extend(lex_swift(&source[code_start..code_end]));
        literal_start = code_end;
    }
    if literal_start < end {
        let mut token = Token::new(&source[literal_start..end]);
        token.in_string = true;
        result.push(token);
    }
    result
}

fn preprocess_swift(mut tokens: Vec<Token>) -> Vec<Token> {
    mark_swift_members(&mut tokens);
    mask_swift_labels(&mut tokens);
    suppress_swift_enum_cases(&mut tokens);
    blank_swift_accessor_headers(&mut tokens);
    blank_swift_generic_parameters(&mut tokens);
    tokens
}

fn split_swift_dot_dot(tokens: Vec<Token>) -> Vec<Token> {
    let mut result = Vec::with_capacity(tokens.len());
    for token in tokens {
        if token.is_code()
            && !token.in_string
            && token.text.starts_with('$')
            && token.text.len() > 1
        {
            let mut sigil = Token::new("$");
            sigil.space_before = token.space_before;
            let mut rest = Token::new(&token.text[1..]);
            rest.space_before = false;
            result.push(sigil);
            result.push(rest);
            continue;
        }
        if token.is_code()
            && !token.in_string
            && token
                .text
                .chars()
                .next()
                .is_some_and(|character| character.is_ascii_digit())
            && token.text.contains('.')
        {
            split_swift_number(&token, &mut result);
            continue;
        }
        if token.is_code() && !token.in_string && token.text == ".." {
            let mut first = Token::new(".");
            first.space_before = token.space_before;
            result.push(first);
            result.push(Token::new("."));
        } else if token.is_code() && !token.in_string && token.text == "?." {
            let mut question = Token::new("?");
            question.space_before = token.space_before;
            result.push(question);
            result.push(Token::new("."));
        } else {
            result.push(token);
        }
    }
    result
}

fn split_swift_number(token: &Token, output: &mut Vec<Token>) {
    let text = token.text.as_str();
    let mut position = 0;
    let mut first = true;
    while position < text.len() {
        let rest = &text[position..];
        let character = rest.chars().next().expect("nonempty number remainder");
        if character == '.' {
            let run = rest
                .chars()
                .take_while(|character| *character == '.')
                .count();
            if run >= 3 {
                push_swift_number_token(output, "...", first, token.space_before);
                position += 3;
            } else {
                for _ in 0..run {
                    push_swift_number_token(output, ".", first, token.space_before);
                    position += 1;
                }
            }
        } else {
            let end = rest.find('.').unwrap_or(rest.len());
            push_swift_number_token(output, &rest[..end], first, token.space_before);
            position += end;
        }
        first = false;
    }
}

fn push_swift_number_token(output: &mut Vec<Token>, text: &str, first: bool, space_before: bool) {
    let mut token = Token::new(text);
    token.space_before = first && space_before;
    output.push(token);
}

fn blank_swift_generic_parameters(tokens: &mut [Token]) {
    let mut blank = Vec::new();
    for index in 0..tokens.len() {
        if tokens[index].text != "func" || tokens[index].member_name {
            continue;
        }
        let Some(name) = crate::domain::lang::common::next_code(tokens, index + 1) else {
            continue;
        };
        let Some(open) = crate::domain::lang::common::next_code(tokens, name + 1) else {
            continue;
        };
        if tokens[open].text != "<" {
            continue;
        }
        let Some(close) = crate::domain::lang::common::matching_delimiter(tokens, open, "<", ">")
        else {
            continue;
        };
        let Some(parameters) = crate::domain::lang::common::next_code(tokens, close + 1) else {
            continue;
        };
        if tokens[parameters].text == "(" {
            blank.extend(name + 1..parameters);
        }
    }
    for index in blank {
        if tokens[index].is_code() {
            tokens[index].text = tokens[index]
                .text
                .chars()
                .filter(|character| matches!(character, '\r' | '\n'))
                .collect();
        }
    }
}

fn blank_swift_accessor_headers(tokens: &mut [Token]) {
    let mut blank = Vec::new();
    for index in 0..tokens.len() {
        if tokens[index].member_name
            || !matches!(
                tokens[index].text.as_str(),
                "get" | "set" | "willSet" | "didSet"
            )
        {
            continue;
        }
        if crate::domain::lang::common::previous_code(tokens, index)
            .is_some_and(|previous| tokens[previous].text == "func")
        {
            continue;
        }
        let Some(body) = swift_accessor_body(tokens, index) else {
            continue;
        };
        if let Some(previous) = crate::domain::lang::common::previous_code(tokens, index)
            && matches!(tokens[previous].text.as_str(), "mutating" | "nonmutating")
        {
            blank.push(previous);
        }
        blank.extend(index + 1..body);
    }
    blank.sort_unstable();
    blank.dedup();
    for index in blank {
        if tokens[index].is_code() {
            tokens[index].text = tokens[index]
                .text
                .chars()
                .filter(|character| matches!(character, '\r' | '\n'))
                .collect();
        }
    }
}

fn swift_accessor_body(tokens: &[Token], name: usize) -> Option<usize> {
    let accessor = tokens[name].text.as_str();
    let mut cursor = crate::domain::lang::common::next_code(tokens, name + 1)?;
    if tokens[cursor].text == "{" {
        return Some(cursor);
    }
    if accessor != "get" && tokens[cursor].text == "(" {
        let close = crate::domain::lang::common::matching_delimiter(tokens, cursor, "(", ")")?;
        cursor = crate::domain::lang::common::next_code(tokens, close + 1)?;
        return (tokens[cursor].text == "{").then_some(cursor);
    }
    if accessor != "get" {
        return None;
    }
    while matches!(tokens[cursor].text.as_str(), "async" | "throws") {
        cursor = crate::domain::lang::common::next_code(tokens, cursor + 1)?;
        if tokens[cursor].text == "(" {
            let close = crate::domain::lang::common::matching_delimiter(tokens, cursor, "(", ")")?;
            cursor = crate::domain::lang::common::next_code(tokens, close + 1)?;
        }
    }
    (tokens[cursor].text == "{").then_some(cursor)
}

fn mark_swift_members(tokens: &mut [Token]) {
    let mut previous: Option<usize> = None;
    for index in 0..tokens.len() {
        let token = &tokens[index];
        if token.is_newline() || token.is_comment() {
            previous = None;
            continue;
        }
        if token.is_whitespace() {
            continue;
        }
        if !token.is_code() {
            continue;
        }
        if previous.is_some_and(|previous| {
            tokens[previous].text == "." && !swift_dot_is_operator(tokens, previous)
        }) && token
            .text
            .chars()
            .next()
            .is_some_and(|character| character.is_alphabetic() || character == '`')
        {
            tokens[index].member_name = true;
        }
        previous = Some(index);
    }
}

fn swift_dot_is_operator(tokens: &[Token], dot: usize) -> bool {
    let mut start = dot;
    let mut cursor = dot;
    while cursor > 0 {
        let mut previous = cursor - 1;
        while previous > 0 && tokens[previous].is_whitespace() {
            previous -= 1;
        }
        if tokens[previous].is_newline()
            || tokens[previous].is_comment()
            || !swift_operator_token(&tokens[previous])
        {
            break;
        }
        start = previous;
        cursor = previous;
    }
    let mut run = String::new();
    for token in &tokens[start..dot] {
        if token.is_code() && !token.is_whitespace() {
            run.push_str(&token.text);
        }
    }
    run.starts_with('.') && !matches!(run.as_str(), "." | "..." | "..<")
}

fn swift_operator_token(token: &Token) -> bool {
    !token.text.is_empty()
        && token.text.chars().all(|character| {
            !character.is_alphanumeric()
                && !matches!(
                    character,
                    ' ' | '\t'
                        | '\n'
                        | '('
                        | ')'
                        | '['
                        | ']'
                        | '{'
                        | '}'
                        | ','
                        | ';'
                        | ':'
                        | '\''
                        | '"'
                        | '`'
                        | '@'
                        | '#'
                        | '$'
                        | '\\'
                )
        })
}

fn mask_swift_labels(tokens: &mut [Token]) {
    let significant: Vec<usize> = tokens
        .iter()
        .enumerate()
        .filter(|(_, token)| token.is_code() && !token.is_whitespace())
        .map(|(index, _)| index)
        .collect();
    for position in 0..significant.len() {
        let index = significant[position];
        if !matches!(tokens[index].text.as_str(), "(" | ",") {
            continue;
        }
        let Some(label_position) = significant.get(position + 1).copied() else {
            continue;
        };
        if !matches!(
            tokens[label_position].text.as_str(),
            "if" | "for" | "while" | "catch" | "guard" | "case" | "init" | "subscript" | "deinit"
        ) {
            continue;
        }
        let Some(mut colon_position) = significant.get(position + 2).copied() else {
            continue;
        };
        if is_swift_identifier(&tokens[colon_position].text) {
            let Some(next) = significant.get(position + 3).copied() else {
                continue;
            };
            colon_position = next;
        }
        if tokens[colon_position].text == ":" {
            tokens[label_position].text.insert(0, '_');
        }
    }
}

fn suppress_swift_enum_cases(tokens: &mut [Token]) {
    let mut previous: Option<usize> = None;
    let mut enum_header = false;
    let mut enum_braces = Vec::new();
    for index in 0..tokens.len() {
        let token = &tokens[index];
        if !token.is_code() || token.is_whitespace() {
            continue;
        }
        match token.text.as_str() {
            "enum" if previous.is_none_or(|previous| tokens[previous].text != ".") => {
                enum_header = true;
            }
            "{" => {
                enum_braces.push(enum_header);
                enum_header = false;
            }
            "}" => {
                enum_braces.pop();
            }
            "case" if enum_braces.last().copied() == Some(true) && !token.member_name => {
                tokens[index].member_name = true;
            }
            _ => {}
        }
        previous = Some(index);
    }
}

pub(crate) fn is_swift_identifier(text: &str) -> bool {
    if text.len() > 2 && text.starts_with('`') && text.ends_with('`') {
        return true;
    }
    crate::domain::lang::script::python::is_python_identifier(text)
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let (tokens, post) = swift_declaration_tokens(tokens);
    context
        .hooks
        .push(Arc::new(SwiftConditionTracker::default()));
    let result = crate::domain::lang::brace::analyze("func", tokens, context);
    context.hooks.pop();
    normalize_swift_functions(context, post);
    result
}

struct AccessorHeader {
    name: String,
    start_line: i64,
    newlines: usize,
}

struct SwiftPostprocess {
    declarations: Vec<SyntheticDeclaration>,
    synthetic_tokens: usize,
    blank_newlines: usize,
    accessor_headers: Vec<AccessorHeader>,
    backtick_names: Vec<(i64, String)>,
    operator_function_line: Option<i64>,
}

struct SyntheticDeclaration {
    name: String,
    start_line: i64,
    synthetic_tokens: usize,
    function_tokens: usize,
    header_newlines: usize,
}

struct SyntheticAction {
    prefix_func: bool,
    replacement: Option<String>,
}

fn swift_declaration_tokens(tokens: Vec<Token>) -> (Vec<Token>, SwiftPostprocess) {
    let mut lines = Vec::with_capacity(tokens.len());
    let mut line = 1_i64;
    for token in &tokens {
        lines.push(line);
        if token.is_newline() {
            line += 1;
        } else {
            line += token.newline_count();
        }
    }
    let accessor_headers = swift_accessor_headers(&tokens, &lines);
    let backtick_names = swift_backtick_names(&tokens, &lines);
    let operator_function_line = swift_operator_function_line(&tokens, &lines);
    let mut function_braces = swift_function_braces(&tokens);
    let mut actions: Vec<Option<SyntheticAction>> =
        std::iter::repeat_with(|| None).take(tokens.len()).collect();
    let mut parameter_after = vec![false; tokens.len()];
    let mut blank_newlines = vec![false; tokens.len()];
    let mut declarations = Vec::new();
    let mut scopes = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        match token.text.as_str() {
            "}" => {
                scopes.pop();
            }
            "{" => scopes.push(function_braces[index]),
            _ => {}
        }
        let in_function = scopes.iter().any(|scope| *scope);
        if token.member_name {
            continue;
        }
        if matches!(
            token.text.as_str(),
            "init" | "init?" | "init!" | "subscript" | "deinit"
        ) {
            if crate::domain::lang::common::previous_code(&tokens, index)
                .is_some_and(|previous| tokens[previous].text == "func")
            {
                continue;
            }
            if let Some(next) = crate::domain::lang::common::next_code(&tokens, index + 1) {
                let (name, parameters, synthetic_tokens, replacement) = match token.text.as_str() {
                    "init" | "subscript" if tokens[next].text == "(" => {
                        (token.text.clone(), false, 1, None)
                    }
                    "init?" | "init!" if tokens[next].text == "(" => {
                        ("init".to_owned(), false, 1, Some("init".to_owned()))
                    }
                    "deinit" if tokens[next].text == "{" => ("deinit".to_owned(), true, 3, None),
                    _ => continue,
                };
                declarations.push(SyntheticDeclaration {
                    name,
                    start_line: lines[index],
                    synthetic_tokens,
                    function_tokens: synthetic_tokens + usize::from(parameters),
                    header_newlines: 0,
                });
                actions[index] = Some(SyntheticAction {
                    prefix_func: true,
                    replacement,
                });
                if parameters {
                    parameter_after[index] = true;
                }
                continue;
            }
        }
        if in_function || !matches!(token.text.as_str(), "var" | "let") {
            continue;
        }
        if crate::domain::lang::common::previous_code(&tokens, index).is_some_and(|previous| {
            matches!(
                tokens[previous].text.as_str(),
                "if" | "guard"
                    | "while"
                    | "for"
                    | "case"
                    | "return"
                    | "else"
                    | "in"
                    | "="
                    | "("
                    | "["
                    | ","
            )
        }) {
            continue;
        }
        let Some(name_index) = crate::domain::lang::common::next_code(&tokens, index + 1) else {
            continue;
        };
        if !is_swift_identifier(&tokens[name_index].text) {
            continue;
        }
        let Some(body) = swift_property_body(&tokens, name_index, &lines) else {
            continue;
        };
        if swift_accessor_block(&tokens, body) {
            continue;
        }
        function_braces[body] = true;
        for header in name_index + 1..body {
            if tokens[header].is_newline() {
                blank_newlines[header] = true;
            }
        }
        let header_newlines = (name_index + 1..body)
            .filter(|header| blank_newlines[*header])
            .count();
        declarations.push(SyntheticDeclaration {
            name: tokens[name_index].text.trim_matches('`').to_owned(),
            start_line: lines[name_index],
            synthetic_tokens: 2,
            function_tokens: 3,
            header_newlines,
        });
        actions[index] = Some(SyntheticAction {
            prefix_func: false,
            replacement: Some("func".to_owned()),
        });
        parameter_after[name_index] = true;
    }
    let synthetic_tokens = declarations
        .iter()
        .map(|declaration| declaration.synthetic_tokens)
        .sum();
    let mut output = Vec::with_capacity(tokens.len() + synthetic_tokens);
    for (index, mut token) in tokens.into_iter().enumerate() {
        if blank_newlines[index] && token.is_newline() {
            token.kind = TokenKind::Code;
        }
        if let Some(action) = actions[index].take() {
            if action.prefix_func {
                let mut func = Token::new("func");
                func.space_before = token.space_before;
                output.push(func);
            }
            if let Some(replacement) = action.replacement {
                token.text = replacement;
            }
        }
        output.push(token);
        if parameter_after[index] {
            output.push(Token::new("("));
            output.push(Token::new(")"));
        }
    }
    let blank_newlines = blank_newlines.into_iter().filter(|blank| *blank).count();
    (
        output,
        SwiftPostprocess {
            declarations,
            synthetic_tokens,
            blank_newlines,
            accessor_headers,
            backtick_names,
            operator_function_line,
        },
    )
}

fn swift_accessor_headers(tokens: &[Token], lines: &[i64]) -> Vec<AccessorHeader> {
    let mut result = Vec::new();
    for index in 0..tokens.len() {
        if tokens[index].member_name
            || !matches!(
                tokens[index].text.as_str(),
                "get" | "set" | "willSet" | "didSet"
            )
        {
            continue;
        }
        if crate::domain::lang::common::previous_code(tokens, index)
            .is_some_and(|previous| tokens[previous].text == "func")
        {
            continue;
        }
        let Some(body) = swift_accessor_body(tokens, index) else {
            continue;
        };
        let newlines = (index + 1..body)
            .map(|header| {
                if tokens[header].is_newline() {
                    1
                } else {
                    tokens[header].newline_count() as usize
                }
            })
            .sum();
        result.push(AccessorHeader {
            name: tokens[index].text.clone(),
            start_line: lines[index],
            newlines,
        });
    }
    result
}

fn swift_backtick_names(tokens: &[Token], lines: &[i64]) -> Vec<(i64, String)> {
    let mut result = Vec::new();
    for index in 0..tokens.len() {
        let text = &tokens[index].text;
        if text.len() <= 2 || !text.starts_with('`') || !text.ends_with('`') {
            continue;
        }
        if crate::domain::lang::common::previous_code(tokens, index).is_some_and(|previous| {
            matches!(tokens[previous].text.as_str(), "func" | "var" | "let")
        }) {
            result.push((lines[index], text.clone()));
        }
    }
    result
}

fn swift_operator_function_line(tokens: &[Token], lines: &[i64]) -> Option<i64> {
    for index in 0..tokens.len() {
        if tokens[index].text != "postfix" {
            continue;
        }
        let Some(function) = crate::domain::lang::common::next_code(tokens, index + 1) else {
            continue;
        };
        if tokens[function].text != "func" {
            continue;
        }
        let Some(name) = crate::domain::lang::common::next_code(tokens, function + 1) else {
            continue;
        };
        if !is_swift_identifier(&tokens[name].text) {
            return Some(lines[function]);
        }
    }
    None
}

fn swift_function_braces(tokens: &[Token]) -> Vec<bool> {
    let mut result = vec![false; tokens.len()];
    for index in 0..tokens.len() {
        if tokens[index].member_name {
            continue;
        }
        match tokens[index].text.as_str() {
            "func" => {
                if let Some(body) = swift_func_body(tokens, index) {
                    result[body] = true;
                }
            }
            "init" | "init?" | "init!" | "subscript" => {
                if let Some(next) = crate::domain::lang::common::next_code(tokens, index + 1)
                    && tokens[next].text == "("
                    && let Some(close) =
                        crate::domain::lang::common::matching_delimiter(tokens, next, "(", ")")
                    && let Some(body) =
                        crate::domain::lang::brace::function_body_open(tokens, close)
                {
                    result[body] = true;
                }
            }
            "deinit" => {
                if let Some(next) = crate::domain::lang::common::next_code(tokens, index + 1)
                    && tokens[next].text == "{"
                {
                    result[next] = true;
                }
            }
            "get" | "set" | "willSet" | "didSet" => {
                if let Some(body) = swift_accessor_body(tokens, index) {
                    result[body] = true;
                }
            }
            _ => {}
        }
    }
    result
}

fn swift_func_body(tokens: &[Token], keyword: usize) -> Option<usize> {
    let name = crate::domain::lang::common::next_code(tokens, keyword + 1)?;
    let mut open = crate::domain::lang::common::next_code(tokens, name + 1)?;
    if matches!(tokens[open].text.as_str(), "<" | "[") {
        let close = crate::domain::lang::common::matching_delimiter(
            tokens,
            open,
            &tokens[open].text.clone(),
            if tokens[open].text == "<" { ">" } else { "]" },
        )?;
        open = crate::domain::lang::common::next_code(tokens, close + 1)?;
    }
    if tokens[open].text != "(" {
        return None;
    }
    let close = crate::domain::lang::common::matching_delimiter(tokens, open, "(", ")")?;
    crate::domain::lang::brace::function_body_open(tokens, close)
}

fn swift_property_body(tokens: &[Token], name: usize, lines: &[i64]) -> Option<usize> {
    let mut cursor = name + 1;
    let mut parentheses = 0_i32;
    let mut brackets = 0_i32;
    let mut angles = 0_i32;
    let mut previous_line = lines[name];
    let mut previous_text = tokens[name].text.as_str();
    while cursor < tokens.len() {
        let token = &tokens[cursor];
        if !token.is_code() || token.text.trim().is_empty() {
            cursor += 1;
            continue;
        }
        let text = token.text.as_str();
        let root = parentheses == 0 && brackets == 0 && angles == 0;
        if root
            && lines[cursor] != previous_line
            && !matches!(
                previous_text,
                ":" | "->" | "&" | "." | "<" | "(" | "[" | "," | "@"
            )
            && !matches!(text, "{" | "=" | "->" | "&" | "." | "?" | "!")
        {
            return None;
        }
        if root && text == "{" {
            return Some(cursor);
        }
        if root && matches!(text, ";" | "}" | ",") {
            return None;
        }
        match text {
            "(" => parentheses += 1,
            ")" => parentheses -= 1,
            "[" => brackets += 1,
            "]" => brackets -= 1,
            "<" => angles += 1,
            ">" => angles -= 1,
            _ => {}
        }
        previous_line = lines[cursor];
        previous_text = text;
        cursor += 1;
    }
    None
}

fn swift_accessor_block(tokens: &[Token], body: usize) -> bool {
    let Some(first) = crate::domain::lang::common::next_code(tokens, body + 1) else {
        return false;
    };
    matches!(
        tokens[first].text.as_str(),
        "get"
            | "set"
            | "willSet"
            | "didSet"
            | "mutating"
            | "nonmutating"
            | "_read"
            | "_modify"
            | "init"
            | "@"
            | "}"
    )
}

fn normalize_swift_functions(context: &mut AnalysisContext, post: SwiftPostprocess) {
    let SwiftPostprocess {
        mut declarations,
        synthetic_tokens,
        blank_newlines,
        accessor_headers,
        backtick_names,
        operator_function_line,
    } = post;
    context.fileinfo.token_count -= (synthetic_tokens + blank_newlines) as i64;
    for declaration in &mut declarations {
        if let Some(function) = context.fileinfo.function_list.iter_mut().find(|function| {
            function.name != "*global*"
                && function.start_line == declaration.start_line
                && function.name.rsplit('.').next() == Some(declaration.name.as_str())
        }) {
            function.token_count -=
                (declaration.function_tokens + declaration.header_newlines) as i64;
        }
    }
    for header in &accessor_headers {
        if let Some(function) = context.fileinfo.function_list.iter_mut().find(|function| {
            function.name == header.name && function.start_line == header.start_line
        }) {
            function.nloc -= header.newlines as i64;
        }
    }
    for header in &accessor_headers {
        let Some(accessor_end) = context
            .fileinfo
            .function_list
            .iter()
            .find(|function| {
                function.name == header.name && function.start_line == header.start_line
            })
            .map(|function| function.end_line)
        else {
            continue;
        };
        let enclosing = context
            .fileinfo
            .function_list
            .iter()
            .enumerate()
            .filter(|(_, function)| {
                function.name != "*global*"
                    && function.start_line <= header.start_line
                    && function.end_line >= accessor_end
                    && !(function.name == header.name && function.start_line == header.start_line)
            })
            .min_by_key(|(_, function)| function.end_line - function.start_line)
            .map(|(index, _)| index);
        if let Some(index) = enclosing {
            context.fileinfo.function_list[index].token_count += 1;
        } else if context.current_function.name == "*global*" {
            context.current_function.token_count += 1;
        } else if let Some(function) = context
            .fileinfo
            .function_list
            .iter_mut()
            .find(|function| function.name == "*global*")
        {
            function.token_count += 1;
        }
    }
    for (line, name) in backtick_names {
        if let Some(function) =
            context.fileinfo.function_list.iter_mut().find(|function| {
                function.start_line == line && function.name == name.trim_matches('`')
            })
        {
            function.name = name.clone();
            if function.long_name.starts_with(name.trim_matches('`')) {
                function
                    .long_name
                    .replace_range(..name.trim_matches('`').len(), &name);
            }
        }
    }
    for function in &mut context.fileinfo.function_list {
        if function.name == "*global*" {
            continue;
        }
        let qualified = function.name.clone();
        let unqualified = qualified
            .rsplit('.')
            .next()
            .unwrap_or(qualified.as_str())
            .to_owned();
        if function.long_name.starts_with(&qualified) {
            function
                .long_name
                .replace_range(..qualified.len(), &unqualified);
        }
        function.name = unqualified;
        function.top_nesting_level = 0;
        if operator_function_line.is_some_and(|line| function.start_line > line) {
            function.defined_in_function = true;
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SwiftConditionKeyword {
    If,
    Guard,
    While,
}

impl SwiftConditionKeyword {
    fn from_text(text: &str) -> Option<Self> {
        match text {
            "if" => Some(Self::If),
            "guard" => Some(Self::Guard),
            "while" => Some(Self::While),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum SwiftPrevious {
    Dot,
    Repeat,
    RepeatMember,
    #[default]
    Other,
}

impl SwiftPrevious {
    fn from_token(token: &Token) -> Self {
        if token.text == "." {
            Self::Dot
        } else if token.text == "repeat" && token.member_name {
            Self::RepeatMember
        } else if token.text == "repeat" {
            Self::Repeat
        } else {
            Self::Other
        }
    }
}

#[derive(Default)]
struct SwiftConditionState {
    lists: Vec<SwiftConditionList>,
    previous: SwiftPrevious,
    repeat_braces: Vec<bool>,
    closed_repeat: bool,
}

impl SwiftConditionState {
    fn process(&mut self, token: &Token, context: &mut AnalysisContext) {
        let previous = self.previous;
        let repeat_while = self.closed_repeat;
        self.closed_repeat = false;
        let text = token.text.as_str();
        if !self.lists.is_empty()
            || SwiftConditionKeyword::from_text(text).is_some()
            || matches!(text, "{" | "}")
        {
            self.read(token, previous, repeat_while, context);
        }
        self.previous = SwiftPrevious::from_token(token);
    }

    fn read(
        &mut self,
        token: &Token,
        previous: SwiftPrevious,
        repeat_while: bool,
        context: &mut AnalysisContext,
    ) {
        let line = context.current_line;
        self.lists
            .retain_mut(|list| list.consume(token, line, context));
        match token.text.as_str() {
            "{" => self.repeat_braces.push(previous == SwiftPrevious::Repeat),
            "}" => {
                if let Some(repeat) = self.repeat_braces.pop() {
                    self.closed_repeat = repeat;
                }
            }
            _ => {}
        }
        if let Some(keyword) = SwiftConditionKeyword::from_text(&token.text)
            && previous != SwiftPrevious::Dot
            && !(keyword == SwiftConditionKeyword::While && repeat_while)
        {
            self.lists.push(SwiftConditionList::new(keyword));
        }
    }
}

struct SwiftConditionList {
    keyword: SwiftConditionKeyword,
    depth: i32,
    angles: i32,
    angle_depth: i32,
    angle_commas: i64,
    angle_closed: bool,
    brace_line: Option<i64>,
    awaiting_brace: bool,
}

impl SwiftConditionList {
    fn new(keyword: SwiftConditionKeyword) -> Self {
        Self {
            keyword,
            depth: 0,
            angles: 0,
            angle_depth: 0,
            angle_commas: 0,
            angle_closed: false,
            brace_line: None,
            awaiting_brace: false,
        }
    }

    fn consume(&mut self, token: &Token, line: i64, context: &mut AnalysisContext) -> bool {
        if self.awaiting_brace {
            self.awaiting_brace = false;
            if swift_brace_is_body(self.keyword, &token.text) {
                return false;
            }
        } else if self.brace_line.is_some_and(|brace_line| brace_line != line) {
            self.brace_line = None;
            return false;
        }
        self.feed(token, line, context)
    }

    fn feed(&mut self, token: &Token, line: i64, context: &mut AnalysisContext) -> bool {
        let text = token.text.as_str();
        if self.angle_closed {
            self.angle_closed = false;
            self.resolve_angle(
                !matches!(
                    text,
                    "(" | ")"
                        | "["
                        | "]"
                        | "{"
                        | "}"
                        | "."
                        | ","
                        | ";"
                        | ":"
                        | "?"
                        | "!"
                        | "=="
                        | "!="
                        | "else"
                ),
                context,
            );
        } else if self.angles > 0 {
            if self.in_angle(token) {
                return true;
            }
            self.resolve_angle(true, context);
        }
        if text == "{" && self.depth == 0 {
            self.depth = 1;
            self.brace_line = Some(line);
            return true;
        }
        if matches!(text, "(" | "[" | "{") {
            self.depth += 1;
        } else if matches!(text, ")" | "]" | "}") {
            self.depth -= 1;
            if self.depth == 0 && self.brace_line == Some(line) {
                self.brace_line = None;
                self.awaiting_brace = true;
                return true;
            }
            return self.depth >= 0;
        } else if self.depth == 0 {
            if text == ";"
                || (text == "else"
                    && self.keyword == SwiftConditionKeyword::Guard
                    && !token.member_name)
            {
                return false;
            }
            if text == "," {
                context.add_condition(1);
            } else if text == "<" {
                self.angles = 1;
            }
        }
        true
    }

    fn in_angle(&mut self, token: &Token) -> bool {
        match token.text.as_str() {
            "<" => self.angles += 1,
            ">" => {
                self.angles -= 1;
                self.angle_closed = self.angles == 0;
            }
            "," => self.angle_commas += i64::from(self.angle_depth == 0),
            "(" | "[" => self.angle_depth += 1,
            ")" | "]" => {
                self.angle_depth -= 1;
                return self.angle_depth >= 0;
            }
            _ => {
                return matches!(
                    token.text.as_str(),
                    "." | ":" | "->" | "?" | "!" | "&" | "..."
                ) || is_swift_identifier(&token.text);
            }
        }
        true
    }

    fn resolve_angle(&mut self, comparison: bool, context: &mut AnalysisContext) {
        if comparison {
            context.add_condition(self.angle_commas);
        }
        self.angles = 0;
        self.angle_depth = 0;
        self.angle_commas = 0;
    }
}

#[derive(Default)]
struct SwiftConditionTracker {
    state: Mutex<SwiftConditionState>,
}

impl TokenHook for SwiftConditionTracker {
    fn process_token(&self, token: Token, context: &mut AnalysisContext) -> Option<Token> {
        if token.is_whitespace() || token.is_comment() || token.is_newline() {
            return Some(token);
        }
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.process(&token, context);
        Some(token)
    }
}

fn swift_brace_is_body(keyword: SwiftConditionKeyword, next: &str) -> bool {
    if next == "else" {
        return keyword != SwiftConditionKeyword::Guard;
    }
    !matches!(
        next,
        "," | "{"
            | "."
            | "("
            | "["
            | "?"
            | "!"
            | "=="
            | "!="
            | "<"
            | ">"
            | "<="
            | ">="
            | "&&"
            | "||"
            | "??"
            | "+"
            | "-"
            | "*"
            | "/"
            | "%"
            | "="
            | "+="
            | "-="
            | "*="
            | "/="
            | "%="
            | "..."
            | "..<"
    )
}
