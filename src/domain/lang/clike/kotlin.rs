use crate::domain::context::AnalysisContext;
use crate::domain::lang::ReaderSpec;
use crate::domain::lang::common::merge_suffixes;
use crate::lex::{Token, TokenKind, TokenizeOptions, tokenize_with_options};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["kt", "kts"],
    language_names: &["kotlin"],
    conditions: &["if", "for", "while", "catch", "&&", "||", "?:"],
    tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

fn tokenize(source: &str) -> Vec<Token> {
    let protected_source = source
        .contains("\"\"\"")
        .then(|| protect_kotlin_raw_strings(source));
    let source = protected_source.as_deref().unwrap_or(source);
    let tokens = tokenize_with_options(
        source,
        TokenizeOptions {
            nested_comments: true,
            triple_quotes: true,
            backtick_strings: true,
            cpp_raw_strings: true,
            wildcard_type_arguments: true,
            ..TokenizeOptions::default()
        },
    );
    let tokens = if protected_source.is_some() {
        tokens
            .into_iter()
            .map(|mut token| {
                if token.text.contains(KOTLIN_RAW_QUOTE_SENTINEL) {
                    token.text = token.text.replace(KOTLIN_RAW_QUOTE_SENTINEL, "\"");
                }
                token
            })
            .collect()
    } else {
        tokens
    };
    let tokens = merge_suffixes(
        group_kotlin_type_arguments(split_kotlin_numbers(tokens)),
        &["!!", "?"],
    );
    let mut result = Vec::with_capacity(tokens.len());
    let mut iterator = tokens.into_iter().peekable();
    while let Some(token) = iterator.next() {
        if token.text == "?" && iterator.peek().is_some_and(|next| next.text == ":") {
            let mut elvis = token;
            elvis.text.push(':');
            result.push(elvis);
            iterator.next();
        } else {
            result.push(token);
        }
    }
    mark_kotlin_members(&mut result);
    mask_kotlin_labels(&mut result);
    blank_kotlin_type_parameters(&mut result);
    blank_kotlin_receivers(&mut result);
    result
}

const KOTLIN_RAW_QUOTE_SENTINEL: char = '\u{1}';

#[derive(Clone, Copy)]
enum KotlinRawState {
    Code,
    LineComment,
    BlockComment(usize),
    Quoted(char),
    RawString,
}

fn protect_kotlin_raw_strings(source: &str) -> String {
    let mut output = String::with_capacity(source.len());
    let mut position = 0;
    let mut state = KotlinRawState::Code;
    while position < source.len() {
        let rest = &source[position..];
        match state {
            KotlinRawState::Code => {
                if rest.starts_with("//") {
                    output.push_str("//");
                    position += 2;
                    state = KotlinRawState::LineComment;
                } else if rest.starts_with("/*") {
                    output.push_str("/*");
                    position += 2;
                    state = KotlinRawState::BlockComment(1);
                } else if rest.starts_with("\"\"\"") {
                    output.push_str("\"\"\"");
                    position += 3;
                    state = KotlinRawState::RawString;
                } else if rest.starts_with('"') {
                    output.push('"');
                    position += 1;
                    state = KotlinRawState::Quoted('"');
                } else if rest.starts_with('\'') {
                    output.push('\'');
                    position += 1;
                    state = KotlinRawState::Quoted('\'');
                } else {
                    let character = rest.chars().next().expect("nonempty Kotlin source");
                    output.push(character);
                    position += character.len_utf8();
                }
            }
            KotlinRawState::LineComment => {
                let character = rest.chars().next().expect("nonempty Kotlin comment");
                output.push(character);
                position += character.len_utf8();
                if character == '\n' {
                    state = KotlinRawState::Code;
                }
            }
            KotlinRawState::BlockComment(depth) => {
                if rest.starts_with("/*") {
                    output.push_str("/*");
                    position += 2;
                    state = KotlinRawState::BlockComment(depth + 1);
                } else if rest.starts_with("*/") {
                    output.push_str("*/");
                    position += 2;
                    state = if depth == 1 {
                        KotlinRawState::Code
                    } else {
                        KotlinRawState::BlockComment(depth - 1)
                    };
                } else {
                    let character = rest.chars().next().expect("nonempty Kotlin comment");
                    output.push(character);
                    position += character.len_utf8();
                }
            }
            KotlinRawState::Quoted(quote) => {
                let character = rest.chars().next().expect("nonempty Kotlin string");
                output.push(character);
                position += character.len_utf8();
                if character == '\\' && position < source.len() {
                    let escaped = source[position..].chars().next().expect("nonempty escape");
                    output.push(escaped);
                    position += escaped.len_utf8();
                } else if character == quote {
                    state = KotlinRawState::Code;
                }
            }
            KotlinRawState::RawString => {
                if rest.starts_with('"') {
                    let run = rest
                        .chars()
                        .take_while(|character| *character == '"')
                        .count();
                    if run >= 3 {
                        for _ in 0..run - 3 {
                            output.push(KOTLIN_RAW_QUOTE_SENTINEL);
                            position += 1;
                        }
                        output.push_str("\"\"\"");
                        position += 3;
                        state = KotlinRawState::Code;
                    } else {
                        output.push_str(&"\"".repeat(run));
                        position += run;
                    }
                } else {
                    let character = rest.chars().next().expect("nonempty Kotlin raw string");
                    output.push(character);
                    position += character.len_utf8();
                }
            }
        }
    }
    output
}

fn split_kotlin_numbers(tokens: Vec<Token>) -> Vec<Token> {
    let mut result = Vec::with_capacity(tokens.len());
    for token in tokens {
        if token.is_code() && !token.in_string && token.text == "?." {
            let mut question = token.clone();
            question.text = "?".to_owned();
            let mut dot = token;
            dot.text = ".".to_owned();
            dot.space_before = false;
            result.push(question);
            result.push(dot);
            continue;
        }
        if !token.is_code()
            || token.in_string
            || !token
                .text
                .chars()
                .next()
                .is_some_and(|character| character.is_ascii_digit())
            || !token.text.contains('.')
        {
            result.push(token);
            continue;
        }
        let mut position = 0;
        let mut first = true;
        while position < token.text.len() {
            let rest = &token.text[position..];
            let end = rest.find('.').unwrap_or(rest.len());
            if end > 0 {
                let mut part = Token::new(&rest[..end]);
                part.space_before = first && token.space_before;
                result.push(part);
                position += end;
                first = false;
            }
            if position < token.text.len() {
                let mut dot = Token::new(".");
                dot.space_before = first && token.space_before;
                result.push(dot);
                position += 1;
                first = false;
            }
        }
    }
    result
}

fn group_kotlin_type_arguments(tokens: Vec<Token>) -> Vec<Token> {
    let mut stack: Vec<(usize, bool)> = Vec::new();
    let mut groups = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        if !token.is_code() || token.in_string {
            continue;
        }
        match token.text.as_str() {
            "<" => stack.push((index, false)),
            "?" => {
                if let Some((_, has_question)) = stack.last_mut() {
                    *has_question = true;
                }
            }
            ">" => {
                if let Some((open, has_question)) = stack.pop()
                    && has_question
                {
                    groups.push((open, index));
                }
            }
            ";" | "{" | "}" => stack.clear(),
            _ => {}
        }
    }
    if groups.is_empty() {
        return tokens;
    }
    groups.sort_by_key(|(open, close)| (*open, std::cmp::Reverse(*close)));
    let mut result = Vec::with_capacity(tokens.len());
    let mut index = 0;
    let mut group = 0;
    while index < tokens.len() {
        if group < groups.len() && groups[group].0 == index {
            let (open, close) = groups[group];
            let mut text = String::new();
            for token in &tokens[open..=close] {
                text.push_str(&token.text);
            }
            let mut grouped = Token::new(text);
            grouped.space_before = tokens[open].space_before;
            result.push(grouped);
            index = close + 1;
            group += 1;
        } else {
            result.push(tokens[index].clone());
            index += 1;
        }
    }
    result
}

fn kotlin_significant(tokens: &[Token]) -> Vec<usize> {
    tokens
        .iter()
        .enumerate()
        .filter(|(_, token)| {
            token.is_code() && !token.is_whitespace() && !token.text.trim().is_empty()
        })
        .map(|(index, _)| index)
        .collect()
}

fn mark_kotlin_members(tokens: &mut [Token]) {
    let significant = kotlin_significant(tokens);
    for position in 0..significant.len() {
        let index = significant[position];
        if !matches!(
            tokens[index].text.as_str(),
            "if" | "for" | "while" | "catch" | "&&" | "||" | "?:"
        ) {
            continue;
        }
        let Some(previous) = position
            .checked_sub(1)
            .map(|previous| significant[previous])
        else {
            continue;
        };
        let mut declaring = matches!(tokens[previous].text.as_str(), "." | "::" | "fun");
        if tokens[previous].text == ">" {
            let mut depth = 0_usize;
            for cursor in (0..position).rev() {
                match tokens[significant[cursor]].text.as_str() {
                    ">" => depth += 1,
                    "<" => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            declaring = cursor > 0 && tokens[significant[cursor - 1]].text == "fun";
                            break;
                        }
                    }
                    _ => {}
                }
            }
        }
        if declaring {
            tokens[index].member_name = true;
        }
    }
}

fn mask_kotlin_labels(tokens: &mut [Token]) {
    let significant = kotlin_significant(tokens);
    for position in 0..significant.len() {
        if !matches!(tokens[significant[position]].text.as_str(), "(" | ",") {
            continue;
        }
        let Some(label) = position.checked_add(1).map(|next| significant[next]) else {
            continue;
        };
        if !matches!(
            tokens[label].text.as_str(),
            "if" | "for" | "while" | "catch"
        ) {
            continue;
        }
        let Some(mut colon) = position.checked_add(2).map(|next| significant[next]) else {
            continue;
        };
        if super::swift::is_swift_identifier(&tokens[colon].text) {
            let Some(next) = position.checked_add(3).map(|next| significant[next]) else {
                continue;
            };
            colon = next;
        }
        if tokens[colon].text == ":" {
            tokens[label].text.insert(0, '_');
        }
    }
}

fn blank_kotlin_type_parameters(tokens: &mut [Token]) {
    let significant = kotlin_significant(tokens);
    let mut blank = Vec::new();
    for position in 0..significant.len() {
        let keyword = significant[position];
        if tokens[keyword].text != "fun" || tokens[keyword].member_name {
            continue;
        }
        for candidate_position in [position + 1, position + 2] {
            let Some(candidate) = significant.get(candidate_position).copied() else {
                continue;
            };
            if tokens[candidate].text != "<" {
                continue;
            }
            if let Some(close) = kotlin_angle_close(&significant, tokens, candidate_position) {
                blank.extend(significant[candidate_position..=close].iter().copied());
            }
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

fn blank_kotlin_receivers(tokens: &mut [Token]) {
    let lines = kotlin_lines(tokens);
    let significant = kotlin_significant(tokens);
    let mut blank = Vec::new();
    for position in 0..significant.len() {
        let keyword = significant[position];
        if tokens[keyword].text != "fun" || tokens[keyword].member_name {
            continue;
        }
        let Some(shape) = kotlin_declaration_shape(&significant, tokens, position) else {
            continue;
        };
        if shape.name <= position || shape.open <= shape.name {
            continue;
        }
        if lines[significant[shape.body]] != lines[keyword] {
            continue;
        }
        if shape.name == position + 1 && shape.open == shape.name + 1 {
            continue;
        }
        blank.extend(significant[position + 1..shape.name].iter().copied());
        blank.extend(significant[shape.name + 1..shape.open].iter().copied());
    }
    for index in blank {
        blank_kotlin_token(&mut tokens[index]);
    }
}

struct KotlinDeclarationShape {
    name: usize,
    open: usize,
    close: usize,
    body: usize,
}

fn kotlin_declaration_shape(
    significant: &[usize],
    tokens: &[Token],
    keyword: usize,
) -> Option<KotlinDeclarationShape> {
    let mut cursor = keyword + 1;
    if significant
        .get(cursor)
        .is_some_and(|index| tokens[*index].text == "<")
    {
        cursor = kotlin_angle_close(significant, tokens, cursor)? + 1;
    }
    while cursor < significant.len() {
        let index = significant[cursor];
        if tokens[index].text == "(" {
            let previous = cursor
                .checked_sub(1)
                .map(|previous| significant[previous])?;
            let previous_text = tokens[previous].text.as_str();
            let candidate = previous_text != "fun"
                && (super::swift::is_swift_identifier(previous_text) || previous_text == ">");
            let close = kotlin_parenthesis_close(significant, tokens, cursor)?;
            if candidate {
                let mut name = cursor - 1;
                if tokens[significant[name]].text == ">" {
                    name = kotlin_angle_open_before(significant, tokens, keyword, name)? - 1;
                }
                if name <= keyword
                    || !super::swift::is_swift_identifier(&tokens[significant[name]].text)
                {
                    return None;
                }
                let body = kotlin_declaration_body(significant, tokens, close)?;
                return Some(KotlinDeclarationShape {
                    name,
                    open: cursor,
                    close,
                    body,
                });
            }
            cursor = close + 1;
            continue;
        }
        if matches!(tokens[index].text.as_str(), "=" | ";" | "{" | "}") {
            return None;
        }
        cursor += 1;
    }
    None
}

fn kotlin_parenthesis_close(significant: &[usize], tokens: &[Token], open: usize) -> Option<usize> {
    let close =
        crate::domain::lang::common::matching_delimiter(tokens, significant[open], "(", ")")?;
    significant.iter().position(|index| *index == close)
}

fn kotlin_angle_open_before(
    significant: &[usize],
    tokens: &[Token],
    keyword: usize,
    close: usize,
) -> Option<usize> {
    let mut stack = Vec::new();
    let mut result = None;
    for position in keyword + 1..=close {
        match tokens[significant[position]].text.as_str() {
            "<" => stack.push(position),
            ">" => {
                let open = stack.pop();
                if position == close {
                    result = open;
                }
            }
            _ => {}
        }
    }
    result
}

fn kotlin_declaration_body(significant: &[usize], tokens: &[Token], close: usize) -> Option<usize> {
    let mut parentheses = 0_usize;
    let mut brackets = 0_usize;
    let mut angles = 0_usize;
    for position in close + 1..significant.len() {
        let index = significant[position];
        let root = parentheses == 0 && brackets == 0 && angles == 0;
        let text = tokens[index].text.as_str();
        if root
            && position > close
            && matches!(
                text,
                "fun" | "val" | "var" | "class" | "interface" | "object"
            )
            && tokens[significant[position - 1]].text != "::"
        {
            return None;
        }
        match text {
            "{" | "=" if root => return Some(position),
            ";" | "}" if root => return None,
            "(" => parentheses += 1,
            ")" => parentheses = parentheses.saturating_sub(1),
            "[" => brackets += 1,
            "]" => brackets = brackets.saturating_sub(1),
            "<" => angles += 1,
            ">" => angles = angles.saturating_sub(1),
            _ => {}
        }
    }
    None
}

fn blank_kotlin_token(token: &mut Token) {
    if token.is_code() {
        token.text = token
            .text
            .chars()
            .filter(|character| matches!(character, '\r' | '\n'))
            .collect();
    }
}

fn kotlin_angle_close(significant: &[usize], tokens: &[Token], open: usize) -> Option<usize> {
    let close =
        crate::domain::lang::common::matching_delimiter(tokens, significant[open], "<", ">")?;
    if significant[open + 1..]
        .iter()
        .take_while(|index| **index < close)
        .any(|index| matches!(tokens[*index].text.as_str(), ";" | "{" | "}" | "="))
    {
        return None;
    }
    significant.iter().position(|index| *index == close)
}

pub fn analyze(
    _filename: &str,
    mut tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let lines = kotlin_lines(&tokens);
    let masked_braces = suppress_kotlin_inner_functions(&mut tokens, &lines);
    let multiline = normalize_kotlin_multiline_headers(&mut tokens, &lines);
    let backtick_names = kotlin_backtick_names(&tokens, &lines);
    let anonymous = kotlin_anonymous_functions(&tokens, &lines);
    let (tokens, anonymous_tokens) = insert_kotlin_anonymous_functions(tokens, &anonymous);
    let lines = kotlin_lines(&tokens);
    let token_adjustments = kotlin_token_adjustments(&tokens, &lines);
    let accessors = kotlin_accessor_declarations(&tokens, &lines);
    let (tokens, synthetic_tokens) = insert_kotlin_accessor_functions(tokens, &accessors);
    let result = crate::domain::lang::brace::analyze("fun", tokens, context);
    normalize_kotlin_accessors(context, &accessors, synthetic_tokens);
    restore_kotlin_backtick_names(context, &backtick_names);
    apply_kotlin_token_adjustments(context, &token_adjustments);
    normalize_kotlin_multiline(context, &multiline);
    normalize_kotlin_nested_functions(context);
    normalize_kotlin_anonymous_functions(context, &anonymous, anonymous_tokens);
    restore_kotlin_inner_function_text(context);
    apply_kotlin_masked_braces(context, &masked_braces);
    result
}

struct KotlinMaskedDeclaration {
    line: i64,
    count: usize,
}

#[derive(Clone, Copy)]
struct KotlinActiveHeader {
    base_depth: usize,
    open: bool,
    line: i64,
    masked: usize,
}

const KOTLIN_INNER_FUN_SENTINEL: &str = "__kotlin_inner_fun__";

fn suppress_kotlin_inner_functions(
    tokens: &mut [Token],
    lines: &[i64],
) -> Vec<KotlinMaskedDeclaration> {
    let significant = kotlin_significant(tokens);
    let mut active: Option<KotlinActiveHeader> = None;
    let mut masked = Vec::new();
    let mut depth = 0_usize;
    for &index in &significant {
        let text = tokens[index].text.as_str();
        let in_parameters = active.is_some_and(|header| header.open && depth > header.base_depth);
        if in_parameters && matches!(text, "{" | "}") && tokens[index].newline_count() == 0 {
            tokens[index].kind = TokenKind::Preprocessor;
            if let Some(header) = active.as_mut() {
                header.masked += 1;
            }
        }
        if text == "fun" {
            if in_parameters {
                tokens[index].text = KOTLIN_INNER_FUN_SENTINEL.to_owned();
                continue;
            }
            active = Some(KotlinActiveHeader {
                base_depth: depth,
                open: false,
                line: lines[index],
                masked: 0,
            });
        }
        match text {
            "(" => {
                depth += 1;
                if let Some(header) = active.as_mut()
                    && !header.open
                {
                    header.base_depth = depth - 1;
                    header.open = true;
                }
            }
            ")" => {
                if let Some(header) = active
                    && header.open
                    && depth == header.base_depth + 1
                {
                    if header.masked > 0 {
                        masked.push(KotlinMaskedDeclaration {
                            line: header.line,
                            count: header.masked,
                        });
                    }
                    active = None;
                }
                depth = depth.saturating_sub(1);
            }
            _ => {}
        }
    }
    masked
}

fn apply_kotlin_masked_braces(
    context: &mut AnalysisContext,
    declarations: &[KotlinMaskedDeclaration],
) {
    let total: usize = declarations
        .iter()
        .map(|declaration| declaration.count)
        .sum();
    context.fileinfo.token_count += total as i64;
    for declaration in declarations {
        let enclosing = context
            .fileinfo
            .function_list
            .iter()
            .enumerate()
            .filter(|(_, function)| {
                function.name != "*global*"
                    && function.start_line < declaration.line
                    && function.end_line > declaration.line
            })
            .min_by_key(|(_, function)| function.end_line - function.start_line)
            .map(|(index, _)| index);
        if let Some(enclosing) = enclosing {
            context.fileinfo.function_list[enclosing].token_count += declaration.count as i64;
        } else {
            context.current_function.token_count += declaration.count as i64;
            context.global_pseudo_function.token_count += declaration.count as i64;
        }
    }
}

fn restore_kotlin_inner_function_text(context: &mut AnalysisContext) {
    restore_kotlin_function_text(&mut context.current_function);
    restore_kotlin_function_text(&mut context.global_pseudo_function);
    for function in &mut context.fileinfo.function_list {
        restore_kotlin_function_text(function);
    }
    for token in &mut context.fileinfo.tokens {
        token.text = token.text.replace(KOTLIN_INNER_FUN_SENTINEL, "fun");
    }
}

fn restore_kotlin_function_text(function: &mut crate::core::model::FunctionInfo) {
    function.name = function.name.replace(KOTLIN_INNER_FUN_SENTINEL, "fun");
    function.long_name = function.long_name.replace(KOTLIN_INNER_FUN_SENTINEL, "fun");
    for parameter in &mut function.full_parameters {
        *parameter = parameter.replace(KOTLIN_INNER_FUN_SENTINEL, "fun");
    }
    if let Some(names) = &mut function.parameter_names {
        for name in names {
            *name = name.replace(KOTLIN_INNER_FUN_SENTINEL, "fun");
        }
    }
    for token in &mut function.tokens {
        token.text = token.text.replace(KOTLIN_INNER_FUN_SENTINEL, "fun");
    }
}

const KOTLIN_ANONYMOUS_SENTINEL: &str = "__kotlin_anonymous_function__";

#[derive(Clone, Copy, PartialEq, Eq)]
enum KotlinAnonymousKind {
    Function,
    Lambda,
}

#[derive(Clone, Copy)]
struct KotlinAnonymousDeclaration {
    index: usize,
    start_line: i64,
    synthetic_tokens: usize,
    header_advance: i64,
    kind: KotlinAnonymousKind,
}

fn kotlin_anonymous_functions(tokens: &[Token], lines: &[i64]) -> Vec<KotlinAnonymousDeclaration> {
    let significant = kotlin_significant(tokens);
    let mut result = Vec::new();
    for position in 0..significant.len() {
        let index = significant[position];
        if tokens[index].text != "fun" || tokens[index].member_name {
            continue;
        }
        let Some(open) = significant.get(position + 1).copied() else {
            continue;
        };
        if tokens[open].text != "(" {
            continue;
        }
        let Some(close) = kotlin_parenthesis_close(&significant, tokens, position + 1) else {
            continue;
        };
        if significant
            .get(close + 1)
            .is_some_and(|next| matches!(tokens[*next].text.as_str(), "." | "->"))
        {
            continue;
        }
        if position > 0
            && matches!(
                tokens[significant[position - 1]].text.as_str(),
                "," | "(" | "[" | "." | "::"
            )
        {
            continue;
        }
        let mut body_line = lines[index];
        for &next_index in &significant[close + 1..] {
            match tokens[next_index].text.as_str() {
                "{" | "=" => {
                    body_line = lines[next_index];
                    break;
                }
                ";" | "}" => break,
                _ => {}
            }
        }
        result.push(KotlinAnonymousDeclaration {
            index,
            start_line: lines[index],
            synthetic_tokens: 1,
            header_advance: (body_line - lines[index]).max(0),
            kind: KotlinAnonymousKind::Function,
        });
    }
    for position in 1..significant.len() {
        let index = significant[position];
        if tokens[index].text != "{"
            || tokens[index].kind == TokenKind::Preprocessor
            || tokens[significant[position - 1]].text != "="
            || !kotlin_lambda_initializer(&significant, tokens, position)
        {
            continue;
        }
        result.push(KotlinAnonymousDeclaration {
            index,
            start_line: lines[index],
            synthetic_tokens: 4,
            header_advance: 0,
            kind: KotlinAnonymousKind::Lambda,
        });
    }
    result.sort_by_key(|declaration| declaration.index);
    result
}

fn kotlin_lambda_initializer(significant: &[usize], tokens: &[Token], brace: usize) -> bool {
    let equals = brace - 1;
    let mut start = equals;
    while start > 0 {
        let previous = significant[start - 1];
        if matches!(tokens[previous].text.as_str(), ";" | "{" | "}") {
            break;
        }
        start -= 1;
    }
    let mut parentheses = 0_usize;
    let mut brackets = 0_usize;
    let mut angles = 0_usize;
    let mut declaration = false;
    let mut arrow = false;
    for position in start..equals {
        let text = tokens[significant[position]].text.as_str();
        let root = parentheses == 0 && brackets == 0 && angles == 0;
        if root && matches!(text, "val" | "var") {
            declaration = true;
        }
        if root && text == "->" {
            arrow = true;
        }
        if root && text == "=" {
            return false;
        }
        match text {
            "(" => parentheses += 1,
            ")" => parentheses = parentheses.saturating_sub(1),
            "[" => brackets += 1,
            "]" => brackets = brackets.saturating_sub(1),
            "<" => angles += 1,
            ">" => angles = angles.saturating_sub(1),
            _ => {}
        }
    }
    declaration && arrow
}

fn insert_kotlin_anonymous_functions(
    tokens: Vec<Token>,
    declarations: &[KotlinAnonymousDeclaration],
) -> (Vec<Token>, usize) {
    let synthetic_tokens = declarations
        .iter()
        .map(|declaration| declaration.synthetic_tokens)
        .sum();
    let mut output = Vec::with_capacity(tokens.len() + synthetic_tokens);
    let mut declaration_position = 0;
    for (index, token) in tokens.into_iter().enumerate() {
        if declaration_position < declarations.len()
            && declarations[declaration_position].index == index
        {
            let declaration = declarations[declaration_position];
            match declaration.kind {
                KotlinAnonymousKind::Function => {
                    output.push(token);
                    output.push(Token::new(KOTLIN_ANONYMOUS_SENTINEL));
                }
                KotlinAnonymousKind::Lambda => {
                    let mut function = Token::new("fun");
                    function.space_before = token.space_before;
                    output.push(function);
                    output.push(Token::new("(anonymous)"));
                    output.push(Token::new("("));
                    output.push(Token::new(")"));
                    output.push(token);
                }
            }
            declaration_position += 1;
        } else {
            output.push(token);
        }
    }
    (output, synthetic_tokens)
}

fn normalize_kotlin_anonymous_functions(
    context: &mut AnalysisContext,
    declarations: &[KotlinAnonymousDeclaration],
    synthetic_tokens: usize,
) {
    context.fileinfo.token_count -= synthetic_tokens as i64;
    for declaration in declarations {
        let Some(target) = context.fileinfo.function_list.iter().position(|function| {
            if function.start_line != declaration.start_line {
                return false;
            }
            match declaration.kind {
                KotlinAnonymousKind::Function => {
                    function.name == KOTLIN_ANONYMOUS_SENTINEL
                        || function
                            .name
                            .ends_with(&format!(".{KOTLIN_ANONYMOUS_SENTINEL}"))
                }
                KotlinAnonymousKind::Lambda => {
                    function.name == "(anonymous)" || function.name.ends_with(".(anonymous)")
                }
            }
        }) else {
            continue;
        };
        let target_end = context.fileinfo.function_list[target].end_line;
        let enclosing = context
            .fileinfo
            .function_list
            .iter()
            .enumerate()
            .filter(|(index, function)| {
                *index != target
                    && function.start_line < declaration.start_line
                    && function.end_line > target_end
            })
            .min_by_key(|(_, function)| function.end_line - function.start_line)
            .map(|(index, _)| index);
        if let Some(enclosing) = enclosing {
            context.fileinfo.function_list[enclosing].nloc -= declaration.header_advance;
        } else if context.current_function.name == "*global*" {
            context.current_function.nloc -= declaration.header_advance;
            context.global_pseudo_function.nloc -= declaration.header_advance;
        }
        let function = &mut context.fileinfo.function_list[target];
        function.token_count -= declaration.synthetic_tokens as i64;
        if declaration.kind == KotlinAnonymousKind::Function {
            function.name.clear();
            if function.long_name.starts_with(KOTLIN_ANONYMOUS_SENTINEL) {
                function
                    .long_name
                    .replace_range(..KOTLIN_ANONYMOUS_SENTINEL.len(), "");
            }
        }
    }
}

struct KotlinMultilineDeclaration {
    start_line: i64,
    name: String,
    blank_newlines: usize,
    header_advance: i64,
}

fn normalize_kotlin_multiline_headers(
    tokens: &mut [Token],
    lines: &[i64],
) -> Vec<KotlinMultilineDeclaration> {
    let significant = kotlin_significant(tokens);
    let mut declarations = Vec::new();
    let mut blank = Vec::new();
    let mut convert = Vec::new();
    for position in 0..significant.len() {
        let keyword = significant[position];
        if tokens[keyword].text != "fun" || tokens[keyword].member_name {
            continue;
        }
        let Some(shape) = kotlin_declaration_shape(&significant, tokens, position) else {
            continue;
        };
        let close = significant[shape.close];
        let body = significant[shape.body];
        if lines[close] == lines[body] {
            continue;
        }
        let name = significant[shape.name];
        blank.extend(significant[position + 1..shape.name].iter().copied());
        blank.extend(significant[shape.name + 1..shape.open].iter().copied());
        let mut blank_newlines = 0;
        for (index, token) in tokens.iter().enumerate().take(body).skip(close + 1) {
            if token.is_code() && !token.text.trim().is_empty() {
                blank.push(index);
            }
            if token.is_newline() {
                convert.push(index);
                blank_newlines += 1;
            }
        }
        declarations.push(KotlinMultilineDeclaration {
            start_line: lines[keyword],
            name: tokens[name].text.clone(),
            blank_newlines,
            header_advance: (lines[body] - lines[keyword]).max(0),
        });
    }
    for index in blank {
        blank_kotlin_token(&mut tokens[index]);
    }
    for index in convert {
        tokens[index].kind = TokenKind::Code;
    }
    declarations
}

fn normalize_kotlin_multiline(
    context: &mut AnalysisContext,
    declarations: &[KotlinMultilineDeclaration],
) {
    let blank_newlines: usize = declarations
        .iter()
        .map(|declaration| declaration.blank_newlines)
        .sum();
    context.fileinfo.token_count -= blank_newlines as i64;
    for declaration in declarations {
        let name = declaration.name.trim_matches('`');
        let Some(target) = context.fileinfo.function_list.iter().position(|function| {
            function.start_line == declaration.start_line
                && (function.name == name || function.name.ends_with(&format!(".{name}")))
        }) else {
            continue;
        };
        context.fileinfo.function_list[target].token_count -= declaration.blank_newlines as i64;
        let target_end = context.fileinfo.function_list[target].end_line;
        let enclosing = context
            .fileinfo
            .function_list
            .iter()
            .enumerate()
            .filter(|(index, function)| {
                *index != target
                    && function.name != "*global*"
                    && function.start_line < declaration.start_line
                    && function.end_line > target_end
            })
            .min_by_key(|(_, function)| function.end_line - function.start_line)
            .map(|(index, _)| index);
        if let Some(enclosing) = enclosing {
            context.fileinfo.function_list[enclosing].nloc -= declaration.header_advance;
        } else if context.current_function.name == "*global*" {
            context.current_function.nloc -= declaration.header_advance;
            context.global_pseudo_function.nloc -= declaration.header_advance;
        }
    }
}

struct KotlinTokenAdjustment {
    start_line: i64,
    name: String,
    count: usize,
}

fn kotlin_token_adjustments(tokens: &[Token], lines: &[i64]) -> Vec<KotlinTokenAdjustment> {
    let significant = kotlin_significant(tokens);
    let mut result = Vec::new();
    for position in 0..significant.len() {
        let keyword = significant[position];
        if tokens[keyword].text != "fun" || tokens[keyword].member_name {
            continue;
        }
        let Some(shape) = kotlin_declaration_shape(&significant, tokens, position) else {
            continue;
        };
        let name = significant[shape.name];
        let count = tokens[keyword + 1..name]
            .iter()
            .filter(|token| token.is_code() && token.text.trim().is_empty())
            .count();
        if count > 0 {
            result.push(KotlinTokenAdjustment {
                start_line: lines[keyword],
                name: tokens[name].text.clone(),
                count,
            });
        }
    }
    result
}

fn apply_kotlin_token_adjustments(
    context: &mut AnalysisContext,
    adjustments: &[KotlinTokenAdjustment],
) {
    for adjustment in adjustments {
        let Some(target) = context.fileinfo.function_list.iter().position(|function| {
            function.start_line == adjustment.start_line
                && (function.name == adjustment.name
                    || function.name.ends_with(&format!(".{}", adjustment.name)))
        }) else {
            continue;
        };
        let target_end = context.fileinfo.function_list[target].end_line;
        let enclosing = context
            .fileinfo
            .function_list
            .iter()
            .enumerate()
            .filter(|(index, function)| {
                *index != target
                    && function.name != "*global*"
                    && function.start_line < adjustment.start_line
                    && function.end_line > target_end
            })
            .min_by_key(|(_, function)| function.end_line - function.start_line)
            .map(|(index, _)| index);
        if let Some(enclosing) = enclosing {
            context.fileinfo.function_list[enclosing].token_count -= adjustment.count as i64;
        }
    }
}

fn normalize_kotlin_nested_functions(context: &mut AnalysisContext) {
    for function in &mut context.fileinfo.function_list {
        if !function.defined_in_function || function.name == "*global*" {
            continue;
        }
        let qualified = function.name.clone();
        let unqualified = qualified
            .rsplit(['.', ':'])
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
    }
}

struct KotlinAccessorDeclaration {
    index: usize,
    name: String,
    start_line: i64,
}

fn kotlin_accessor_declarations(tokens: &[Token], lines: &[i64]) -> Vec<KotlinAccessorDeclaration> {
    let significant = kotlin_significant(tokens);
    let mut result = Vec::new();
    let mut square_depth = 0_usize;
    for position in 0..significant.len() {
        let index = significant[position];
        match tokens[index].text.as_str() {
            "[" => square_depth += 1,
            "]" => square_depth = square_depth.saturating_sub(1),
            _ => {}
        }
        let name = tokens[index].text.as_str();
        if square_depth > 0 || !matches!(name, "get" | "set") || tokens[index].member_name {
            continue;
        }
        let Some(open) = significant.get(position + 1).copied() else {
            continue;
        };
        if tokens[open].text != "(" {
            continue;
        }
        let Some(close) = kotlin_parenthesis_close(&significant, tokens, position + 1) else {
            continue;
        };
        if name == "get" && close != position + 2 {
            continue;
        }
        let Some(previous) = position
            .checked_sub(1)
            .map(|previous| significant[previous])
        else {
            continue;
        };
        if matches!(
            tokens[previous].text.as_str(),
            "." | "::"
                | "@"
                | ":"
                | "="
                | "typealias"
                | "("
                | "["
                | "?:"
                | "fun"
                | "class"
                | "interface"
                | "object"
        ) {
            continue;
        }
        if !kotlin_accessor_has_body(&significant, tokens, lines, close) {
            continue;
        }
        result.push(KotlinAccessorDeclaration {
            index,
            name: name.to_owned(),
            start_line: lines[index],
        });
    }
    result
}

fn kotlin_accessor_has_body(
    significant: &[usize],
    tokens: &[Token],
    lines: &[i64],
    close: usize,
) -> bool {
    let mut previous_line = lines[significant[close]];
    for &index in &significant[close + 1..] {
        let text = tokens[index].text.as_str();
        if matches!(text, "{" | "=") {
            return true;
        }
        if matches!(text, ";" | "}") {
            return false;
        }
        if lines[index] != previous_line
            && matches!(
                text,
                "fun" | "val" | "var" | "class" | "interface" | "object" | "get" | "set"
            )
        {
            return false;
        }
        previous_line = lines[index];
    }
    false
}

fn insert_kotlin_accessor_functions(
    tokens: Vec<Token>,
    accessors: &[KotlinAccessorDeclaration],
) -> (Vec<Token>, usize) {
    let synthetic_tokens = accessors.len();
    let mut output = Vec::with_capacity(tokens.len() + synthetic_tokens);
    let mut accessor_position = 0;
    for (index, token) in tokens.into_iter().enumerate() {
        if accessor_position < accessors.len() && accessors[accessor_position].index == index {
            let mut function = Token::new("fun");
            function.space_before = token.space_before;
            output.push(function);
            accessor_position += 1;
        }
        output.push(token);
    }
    (output, synthetic_tokens)
}

fn normalize_kotlin_accessors(
    context: &mut AnalysisContext,
    accessors: &[KotlinAccessorDeclaration],
    synthetic_tokens: usize,
) {
    context.fileinfo.token_count -= synthetic_tokens as i64;
    for accessor in accessors {
        if let Some(function) = context.fileinfo.function_list.iter_mut().find(|function| {
            function.start_line == accessor.start_line
                && (function.name == accessor.name
                    || function.name.ends_with(&format!(".{}", accessor.name)))
        }) {
            function.token_count -= 1;
            function.full_parameters.clear();
            function.parameter_names = None;
            function.long_name = function.name.clone();
        }
    }
}

fn kotlin_lines(tokens: &[Token]) -> Vec<i64> {
    let mut lines = Vec::with_capacity(tokens.len());
    let mut line = 1_i64;
    for token in tokens {
        lines.push(line);
        if token.is_newline() {
            line += 1;
        } else {
            line += token.newline_count();
        }
    }
    lines
}

fn kotlin_backtick_names(tokens: &[Token], lines: &[i64]) -> Vec<(i64, String)> {
    let significant = kotlin_significant(tokens);
    let mut result = Vec::new();
    for position in 0..significant.len() {
        let index = significant[position];
        let text = &tokens[index].text;
        if text.len() <= 2 || !text.starts_with('`') || !text.ends_with('`') {
            continue;
        }
        let previous = position
            .checked_sub(1)
            .map(|previous| significant[previous]);
        let next = significant.get(position + 1).copied();
        let declaration = previous
            .is_some_and(|previous| matches!(tokens[previous].text.as_str(), "fun" | "."))
            && next.is_some_and(|next| matches!(tokens[next].text.as_str(), "(" | "<"));
        if declaration {
            result.push((lines[index], text.clone()));
        }
    }
    result
}

fn restore_kotlin_backtick_names(context: &mut AnalysisContext, names: &[(i64, String)]) {
    for function in &mut context.fileinfo.function_list {
        let Some((_, name)) = names.iter().find(|(line, name)| {
            function.start_line == *line && function.name == name.trim_matches('`')
        }) else {
            continue;
        };
        function.name = name.clone();
        let unqualified = name.trim_matches('`');
        if function.long_name.starts_with(unqualified) {
            function.long_name.replace_range(..unqualified.len(), name);
        }
    }
}
