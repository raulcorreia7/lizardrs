use super::common::merge_suffixes;
use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_with_options, Token, TokenizeOptions};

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
    let tokens = merge_suffixes(
        tokenize_with_options(
            source,
            TokenizeOptions {
                nested_comments: true,
                triple_quotes: true,
                backtick_strings: true,
                cpp_raw_strings: true,
                ..TokenizeOptions::default()
            },
        ),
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
        let Some(previous) = position.checked_sub(1).map(|previous| significant[previous]) else {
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
                            declaring = cursor > 0
                                && tokens[significant[cursor - 1]].text == "fun";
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
        if !matches!(tokens[label].text.as_str(), "if" | "for" | "while" | "catch") {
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
        let Some(shape) = kotlin_declaration_shape(&significant, tokens, &lines, position) else {
            continue;
        };
        if shape.name <= position || shape.open <= shape.name {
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
}

fn kotlin_declaration_shape(
    significant: &[usize],
    tokens: &[Token],
    lines: &[i64],
    keyword: usize,
) -> Option<KotlinDeclarationShape> {
    let keyword_line = lines[significant[keyword]];
    let mut cursor = keyword + 1;
    if significant.get(cursor).is_some_and(|index| tokens[*index].text == "<") {
        cursor = kotlin_angle_close(significant, tokens, cursor)? + 1;
    }
    while cursor < significant.len() {
        let index = significant[cursor];
        if lines[index] != keyword_line {
            return None;
        }
        if tokens[index].text == "(" {
            let previous = cursor.checked_sub(1).map(|previous| significant[previous])?;
            let previous_text = tokens[previous].text.as_str();
            let candidate = super::swift::is_swift_identifier(previous_text) || previous_text == ">";
            let close = kotlin_parenthesis_close(significant, tokens, cursor)?;
            if candidate {
                let mut name = cursor - 1;
                if tokens[significant[name]].text == ">" {
                    name = kotlin_angle_open_before(significant, tokens, keyword, name)? - 1;
                }
                if name <= keyword || !super::swift::is_swift_identifier(&tokens[significant[name]].text) {
                    return None;
                }
                kotlin_declaration_body(significant, tokens, lines, keyword_line, close)?;
                return Some(KotlinDeclarationShape { name, open: cursor });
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

fn kotlin_parenthesis_close(
    significant: &[usize],
    tokens: &[Token],
    open: usize,
) -> Option<usize> {
    let close = super::common::matching_delimiter(tokens, significant[open], "(", ")")?;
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

fn kotlin_declaration_body(
    significant: &[usize],
    tokens: &[Token],
    lines: &[i64],
    keyword_line: i64,
    close: usize,
) -> Option<usize> {
    let mut parentheses = 0_usize;
    let mut brackets = 0_usize;
    let mut angles = 0_usize;
    for position in close + 1..significant.len() {
        let index = significant[position];
        if lines[index] != keyword_line {
            return None;
        }
        let root = parentheses == 0 && brackets == 0 && angles == 0;
        match tokens[index].text.as_str() {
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

fn kotlin_angle_close(
    significant: &[usize],
    tokens: &[Token],
    open: usize,
) -> Option<usize> {
    let close = super::common::matching_delimiter(tokens, significant[open], "<", ">")?;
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
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let lines = kotlin_lines(&tokens);
    let backtick_names = kotlin_backtick_names(&tokens, &lines);
    let anonymous = kotlin_anonymous_functions(&tokens, &lines);
    let (tokens, anonymous_tokens) = insert_kotlin_anonymous_functions(tokens, &anonymous);
    let lines = kotlin_lines(&tokens);
    let accessors = kotlin_accessor_declarations(&tokens, &lines);
    let (tokens, synthetic_tokens) = insert_kotlin_accessor_functions(tokens, &accessors);
    let result = super::brace::analyze("fun", tokens, context);
    normalize_kotlin_accessors(context, &accessors, synthetic_tokens);
    restore_kotlin_backtick_names(context, &backtick_names);
    normalize_kotlin_nested_functions(context);
    normalize_kotlin_anonymous_functions(context, &anonymous, anonymous_tokens);
    result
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

fn kotlin_anonymous_functions(
    tokens: &[Token],
    lines: &[i64],
) -> Vec<KotlinAnonymousDeclaration> {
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
        if significant.get(close + 1).is_some_and(|next| {
            matches!(tokens[*next].text.as_str(), "." | "->")
        }) {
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
        for next in close + 1..significant.len() {
            let next_index = significant[next];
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

fn kotlin_lambda_initializer(
    significant: &[usize],
    tokens: &[Token],
    brace: usize,
) -> bool {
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
        if declaration_position < declarations.len() && declarations[declaration_position].index == index {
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
                        || function.name.ends_with(&format!(".{KOTLIN_ANONYMOUS_SENTINEL}"))
                }
                KotlinAnonymousKind::Lambda => {
                    function.name == "(anonymous)"
                        || function.name.ends_with(".(anonymous)")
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
                    && function.start_line <= declaration.start_line
                    && function.end_line >= target_end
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

fn normalize_kotlin_nested_functions(context: &mut AnalysisContext) {
    for function in &mut context.fileinfo.function_list {
        if !function.defined_in_function || function.name == "*global*" {
            continue;
        }
        let qualified = function.name.clone();
        let unqualified = qualified
            .rsplit(|character| matches!(character, '.' | ':'))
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

fn kotlin_accessor_declarations(
    tokens: &[Token],
    lines: &[i64],
) -> Vec<KotlinAccessorDeclaration> {
    let significant = kotlin_significant(tokens);
    let mut result = Vec::new();
    for position in 0..significant.len() {
        let index = significant[position];
        let name = tokens[index].text.as_str();
        if !matches!(name, "get" | "set") || tokens[index].member_name {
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
        let Some(previous) = position.checked_sub(1).map(|previous| significant[previous]) else {
            continue;
        };
        if matches!(
            tokens[previous].text.as_str(),
            "." | "::" | "@" | ":" | "=" | "typealias" | "(" | "[" | "?:" | "fun"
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
    for position in close + 1..significant.len() {
        let index = significant[position];
        let text = tokens[index].text.as_str();
        if matches!(text, "{" | "=") {
            return true;
        }
        if matches!(text, ";" | "}") {
            return false;
        }
        if lines[index] != previous_line
            && matches!(text, "fun" | "val" | "var" | "class" | "interface" | "object" | "get" | "set")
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
        let previous = position.checked_sub(1).map(|previous| significant[previous]);
        let next = significant.get(position + 1).copied();
        let declaration = previous.is_some_and(|previous| {
            matches!(tokens[previous].text.as_str(), "fun" | ".")
        }) && next.is_some_and(|next| matches!(tokens[next].text.as_str(), "(" | "<"));
        if declaration {
            result.push((lines[index], text.clone()));
        }
    }
    result
}

fn restore_kotlin_backtick_names(
    context: &mut AnalysisContext,
    names: &[(i64, String)],
) {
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
