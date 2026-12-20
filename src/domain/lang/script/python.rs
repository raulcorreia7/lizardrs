use crate::core::model::{FunctionInfo, SourceToken};
use crate::domain::context::AnalysisContext;
use crate::domain::lang::ReaderSpec;
use crate::domain::lang::common::{is_code, previous_code};
use crate::lex::{SoftKeyword, Token, TokenKind, tokenize_script};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["py"],
    language_names: &["python"],
    conditions: &[
        "if", "elif", "for", "while", "except", "finally", "and", "or", "case",
    ],
    tokenize: tokenize_python,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

struct PendingFunction {
    name_index: usize,
    open: usize,
    close: usize,
    colon: usize,
    type_parameters: Option<(usize, usize)>,
    inline_suite: bool,
    started: bool,
    enclosing: Option<FunctionInfo>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ParameterState {
    Declaration,
    Default,
    TypeAnnotation,
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    analyze_keyword("def", tokens, context)
}

pub(crate) fn analyze_keyword(
    keyword: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let python = context.language_names.iter().any(|name| name == "python");
    let mut pending: Option<PendingFunction> = None;
    let mut invalid_active = false;
    let mut indents = vec![0_usize];
    let mut physical_line_start = true;
    let mut indentation = 0_usize;
    let mut statement_indent = 0_usize;
    let mut line_code_count = 0_usize;
    let mut delimiter_depth = 0_usize;
    let mut inline_suite = false;
    let mut inline_body_started = false;
    let mut inline_docstring_pending = false;
    let mut index = 0;

    while index < tokens.len() {
        let token = &tokens[index];
        if token.is_newline() {
            if python && token.in_string && token.interpolation_delimiter {
                record_python_fstring_continuation(context);
            }
            if inline_suite && delimiter_depth == 0 && !token.in_string {
                finish_inline_suite(context);
                inline_suite = false;
            }
            inline_docstring_pending = false;
            let _ = context.process_token_ref(token);
            physical_line_start = true;
            indentation = 0;
            line_code_count = 0;
            if delimiter_depth == 0 && !token.in_string {
                statement_indent = 0;
                context.current_indent = 0;
            }
            index += 1;
            continue;
        }
        if token.is_whitespace() {
            if physical_line_start {
                indentation += whitespace_width(&token.text);
            }
            index += 1;
            continue;
        }
        if token.is_comment() {
            if python && let Some(directive) = python_forgive_comment(&token.text) {
                let mut normalized = token.clone();
                normalized.text = directive;
                let _ = context.process_token_ref(&normalized);
                index += 1;
                continue;
            }
            let _ = context.process_token_ref(token);
            index += 1;
            continue;
        }

        if physical_line_start
            && delimiter_depth > 0
            && !token.in_string
            && matches!(token.text.as_str(), "def" | "class")
        {
            delimiter_depth = 0;
        }
        let continuation = is_continuation(token);
        let statement_start =
            physical_line_start && delimiter_depth == 0 && !continuation && !token.in_string;
        if statement_start {
            statement_indent = indentation;
            context.current_indent = statement_indent;
            if context.current_function.name == "*global*"
                || context.current_function.long_name.ends_with(')')
            {
                set_python_nesting(context, &mut indents, indentation, &token.text);
            }
            physical_line_start = false;
            line_code_count = 0;
        } else if physical_line_start {
            context.current_indent = statement_indent;
            physical_line_start = false;
        }

        if continuation {
            context.current_indent = statement_indent;
            let _ = context.process_token_ref(token);
            if python
                && let Some(declaration) = pending.as_mut()
                && !declaration.started
                && declaration.enclosing.is_none()
            {
                declaration.enclosing = Some(context.current_function.clone());
            }
            line_code_count += 1;
            index += 1;
            continue;
        }

        let async_declaration = line_code_count == 1
            && previous_code(&tokens, index)
                .is_some_and(|previous| tokens[previous].text == "async");
        if !token.in_string && token.text == keyword && (statement_start || async_declaration) {
            pending = python_declaration(&tokens, index, statement_indent, context.current_line)
                .or_else(|| {
                    invalid_python_declaration(
                        &tokens,
                        index,
                        statement_indent,
                        context.current_line,
                    )
                });
        }

        let inline_docstring_start = inline_suite
            && !inline_body_started
            && is_triple_quoted(&token.text)
            && python_standalone_string(&tokens, index);
        if inline_suite && !inline_body_started && !python_prefix_before_triple(&tokens, index) {
            inline_body_started = true;
        }
        let inline_docstring_line = inline_docstring_pending
            && is_code(token)
            && !token.is_newline()
            && !token.is_whitespace()
            && !token.is_comment()
            && token.text != ";"
            && !is_continuation(token);
        if inline_docstring_line {
            inline_docstring_pending = false;
        }
        let prefixed = python_prefixed_string(&tokens, index);
        let nloc_adjustment = if python
            && !token.in_string
            && is_triple_quoted(&token.text)
            && python_standalone_string(&tokens, index)
        {
            let count = if inline_docstring_start {
                token.newline_count()
            } else if prefixed {
                token.newline_count() + 1
            } else {
                token.newline_count() + i64::from(context.newline)
            };
            Some(count)
        } else {
            None
        };
        let processed = context.process_token_ref(token);
        let did_process = processed.is_some();
        if did_process {
            if let Some(count) = nloc_adjustment {
                context.add_nloc(-count);
            }
            if inline_docstring_line {
                context.add_nloc(1);
                context.newline = false;
            }
            if inline_docstring_start && token.newline_count() > 0 {
                inline_docstring_pending = true;
            }
            if token.newline_count() > 0 && !token.is_newline() {
                context.newline = false;
            }
        }
        if did_process
            && pending
                .as_ref()
                .is_some_and(|declaration| !declaration.started && declaration.name_index == index)
        {
            let invalid_declaration = pending
                .as_ref()
                .is_some_and(|declaration| declaration.colon == usize::MAX);
            if invalid_active {
                discard_invalid_function(context);
            }
            if let Some(enclosing) = pending
                .as_mut()
                .and_then(|declaration| declaration.enclosing.take())
            {
                context.current_function = enclosing;
            }
            start_python_function(context, &tokens[index].text, python);
            pending.as_mut().expect("pending declaration").started = true;
            invalid_active = invalid_declaration;
        }

        match token.text.as_str() {
            "(" | "[" | "{" => delimiter_depth += 1,
            ")" | "]" | "}" => delimiter_depth = delimiter_depth.saturating_sub(1),
            _ => {}
        }

        if did_process
            && pending
                .as_ref()
                .is_some_and(|declaration| declaration.started && declaration.colon == index)
        {
            let declaration = pending.take().expect("pending declaration");
            append_declaration(context, &tokens, &declaration);
            inline_suite = declaration.inline_suite;
            inline_body_started = false;
            inline_docstring_pending = false;
        }
        line_code_count += 1;
        index += 1;
    }

    if context.generated_code {
        context.discard_unclosed_function = true;
    } else {
        if inline_suite {
            finish_inline_suite(context);
        }
        while indents.len() > 1 {
            indents.pop();
            context.pop_nesting();
        }
    }
    Ok(())
}

fn discard_invalid_function(context: &mut AnalysisContext) {
    context.pending_function = false;
    context.current_function = context
        .stacked_functions
        .pop()
        .unwrap_or_else(|| context.global_pseudo_function.clone());
}

fn start_python_function(context: &mut AnalysisContext, name: &str, python: bool) {
    context.start_function(name);
    // Python attaches the function nesting when the indented body starts.
    context.nesting_stack.pop();
    context.pending_function = true;
    if python {
        context.current_function.defined_in_function = false;
    }
}

fn finish_inline_suite(context: &mut AnalysisContext) {
    context.add_bare_nesting();
    context.pop_nesting();
}

fn set_python_nesting(
    context: &mut AnalysisContext,
    indents: &mut Vec<usize>,
    spaces: usize,
    token: &str,
) {
    while indents.last().is_some_and(|indent| *indent > spaces) && !token.starts_with(')') {
        indents.pop();
        context.pop_nesting();
    }
    if indents.last().is_some_and(|indent| *indent < spaces) {
        indents.push(spaces);
        context.add_bare_nesting();
    }
}

fn invalid_python_declaration(
    tokens: &[Token],
    def_index: usize,
    _indent: usize,
    _start_line: i64,
) -> Option<PendingFunction> {
    let name_index = next_python_code(tokens, def_index + 1)?;
    if !is_python_identifier(&tokens[name_index].text) {
        return None;
    }
    Some(PendingFunction {
        name_index,
        open: usize::MAX,
        close: usize::MAX,
        colon: usize::MAX,
        type_parameters: None,
        inline_suite: false,
        started: false,
        enclosing: None,
    })
}

fn python_declaration(
    tokens: &[Token],
    def_index: usize,
    _indent: usize,
    _start_line: i64,
) -> Option<PendingFunction> {
    let name_index = next_python_code(tokens, def_index + 1)?;
    if !is_python_identifier(&tokens[name_index].text) {
        return None;
    }

    let mut cursor = next_python_code(tokens, name_index + 1)?;
    let mut type_parameters = None;
    if tokens[cursor].text == "[" {
        let close = matching_python_delimiter(tokens, cursor)?;
        type_parameters = Some((cursor, close));
        cursor = next_python_code(tokens, close + 1)?;
    }
    if tokens[cursor].text != "(" {
        return None;
    }
    let open = cursor;
    let close = matching_python_delimiter(tokens, open)?;
    let colon = python_header_colon(tokens, close)?;
    let inline_suite = python_inline_suite(tokens, colon);
    Some(PendingFunction {
        name_index,
        open,
        close,
        colon,
        type_parameters,
        inline_suite,
        started: false,
        enclosing: None,
    })
}

fn python_header_colon(tokens: &[Token], close: usize) -> Option<usize> {
    let mut cursor = next_python_code(tokens, close + 1)?;
    if tokens[cursor].text == ":" {
        return Some(cursor);
    }
    if tokens[cursor].text != "->" {
        return None;
    }

    cursor = next_python_code(tokens, cursor + 1)?;
    let mut depth = 0_i32;
    let mut lambda_heads = 0_usize;
    while cursor < tokens.len() {
        let token = &tokens[cursor];
        if !is_code(token)
            || token.is_whitespace()
            || token.is_comment()
            || token.in_string
            || is_continuation(token)
        {
            cursor += 1;
            continue;
        }
        match token.text.as_str() {
            "def" | "class" if depth == 0 => return None,
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth -= 1,
            "lambda" if depth == 0 => lambda_heads += 1,
            ":" if depth == 0 => {
                if lambda_heads == 0 {
                    return Some(cursor);
                }
                lambda_heads -= 1;
            }
            _ => {}
        }
        cursor += 1;
    }
    None
}

fn python_inline_suite(tokens: &[Token], colon: usize) -> bool {
    for token in &tokens[colon + 1..] {
        if token.is_newline() && !token.in_string {
            return false;
        }
        if token.is_whitespace() || token.is_comment() || is_continuation(token) {
            continue;
        }
        if is_code(token) {
            return true;
        }
    }
    false
}

fn append_declaration(
    context: &mut AnalysisContext,
    tokens: &[Token],
    declaration: &PendingFunction,
) {
    if let Some((open, close)) = declaration.type_parameters {
        for token in &tokens[open..=close] {
            if is_code(token) && !is_continuation(token) {
                add_long_token(context, token);
            }
        }
    }
    context.add_to_long_name("(");
    append_parameters(context, &tokens[declaration.open + 1..declaration.close]);
    context.add_to_long_name(" )");
}

fn append_parameters(context: &mut AnalysisContext, tokens: &[Token]) {
    let mut state = ParameterState::Declaration;
    let mut brackets = 0_i32;
    let mut lambda_heads = 0_usize;
    for token in tokens {
        if !is_code(token) || is_continuation(token) {
            continue;
        }
        if token.interpolation_delimiter {
            if state == ParameterState::TypeAnnotation {
                add_long_token(context, token);
            } else {
                add_parameter_continuation(context, token);
            }
            continue;
        }
        match state {
            ParameterState::Declaration => match token.text.as_str() {
                "[" => {
                    brackets = 1;
                    state = ParameterState::TypeAnnotation;
                    add_long_token(context, token);
                }
                "(" | "{" | "lambda" => {
                    brackets = 0;
                    lambda_heads = 0;
                    state = ParameterState::Default;
                    process_default_parameter(context, token, &mut brackets, &mut lambda_heads);
                    if brackets < 0 || (brackets == 0 && lambda_heads == 0) {
                        state = ParameterState::Declaration;
                    }
                }
                _ => context.parameter(&token.text, None),
            },
            ParameterState::Default => {
                process_default_parameter(context, token, &mut brackets, &mut lambda_heads);
                if brackets < 0 || (brackets == 0 && lambda_heads == 0) {
                    state = ParameterState::Declaration;
                }
            }
            ParameterState::TypeAnnotation => {
                add_long_token(context, token);
                match token.text.as_str() {
                    "[" => brackets += 1,
                    "]" => brackets -= 1,
                    _ => {}
                }
                if brackets == 0 {
                    state = ParameterState::Declaration;
                }
            }
        }
    }
}

fn add_parameter_continuation(context: &mut AnalysisContext, token: &Token) {
    context.add_to_long_name(" ");
    context.add_to_long_name(&token.text);
    if let Some(last) = context.current_function.full_parameters.last_mut() {
        last.push(' ');
        last.push_str(&token.text);
    }
}

fn process_default_parameter(
    context: &mut AnalysisContext,
    token: &Token,
    brackets: &mut i32,
    lambda_heads: &mut usize,
) {
    if token.text == "," {
        add_parameter_continuation(context, token);
    } else {
        context.parameter(&token.text, None);
    }
    match token.text.as_str() {
        "(" | "[" | "{" => *brackets += 1,
        ")" | "]" | "}" => *brackets -= 1,
        "lambda" if *brackets == 0 => *lambda_heads += 1,
        ":" if *brackets == 0 && *lambda_heads > 0 => *lambda_heads -= 1,
        _ => {}
    }
}

fn add_long_token(context: &mut AnalysisContext, token: &Token) {
    context.add_to_long_name(" ");
    context.add_to_long_name(&token.text);
}

fn matching_python_delimiter(tokens: &[Token], open: usize) -> Option<usize> {
    let mut closers = vec![match tokens[open].text.as_str() {
        "(" => ")",
        "[" => "]",
        "{" => "}",
        _ => return None,
    }];
    for (index, token) in tokens.iter().enumerate().skip(open + 1) {
        if !is_code(token) || is_continuation(token) {
            continue;
        }
        match token.text.as_str() {
            "(" => closers.push(")"),
            "[" => closers.push("]"),
            "{" => closers.push("}"),
            ")" | "]" | "}" => {
                if closers.last().copied() != Some(token.text.as_str()) {
                    return None;
                }
                closers.pop();
                if closers.is_empty() {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

fn next_python_code(tokens: &[Token], mut index: usize) -> Option<usize> {
    while index < tokens.len() {
        if is_code(&tokens[index])
            && !tokens[index].text.trim().is_empty()
            && !is_continuation(&tokens[index])
        {
            return Some(index);
        }
        index += 1;
    }
    None
}

pub(crate) fn is_python_identifier(text: &str) -> bool {
    let mut characters = text.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    (first.is_alphabetic() || first == '_')
        && characters.all(|character| character.is_alphanumeric() || character == '_')
}

fn python_prefixed_string(tokens: &[Token], index: usize) -> bool {
    !tokens[index].space_before
        && previous_code(tokens, index)
            .is_some_and(|previous| python_string_prefix(&tokens[previous].text).is_some())
}

fn python_prefix_before_triple(tokens: &[Token], index: usize) -> bool {
    if python_string_prefix(&tokens[index].text).is_none() {
        return false;
    }
    let Some(next) = next_python_code(tokens, index + 1) else {
        return false;
    };
    next == index + 1 && !tokens[next].space_before && is_triple_quoted(&tokens[next].text)
}

fn is_triple_quoted(text: &str) -> bool {
    text.starts_with("\"\"\"") || text.starts_with("'''")
}

fn python_standalone_string(tokens: &[Token], index: usize) -> bool {
    let Some(mut previous) = previous_code(tokens, index) else {
        return true;
    };
    if !tokens[index].space_before
        && python_string_prefix(&tokens[previous].text).is_some()
        && let Some(before_prefix) = previous_code(tokens, previous)
    {
        previous = before_prefix;
    }
    !matches!(
        tokens[previous].text.as_str(),
        "=" | "+="
            | "-="
            | "*="
            | "/="
            | "%="
            | "//="
            | "**="
            | "&="
            | "|="
            | "^="
            | "<<="
            | ">>="
            | "("
            | "return"
            | ","
            | "["
            | "+"
            | "-"
            | "*"
            | "/"
            | "//"
            | "%"
    )
}

fn python_forgive_comment(text: &str) -> Option<String> {
    let mut directive = text.trim_start();
    while let Some(rest) = directive.strip_prefix('#') {
        directive = rest.trim_start();
    }
    if directive.starts_with("lizard forgive global") {
        Some("#lizard forgive global".to_owned())
    } else if directive.starts_with("lizard forgives(") {
        Some(format!("#{directive}"))
    } else if directive.starts_with("lizard forgive") {
        Some("#lizard forgive".to_owned())
    } else {
        None
    }
}

fn whitespace_width(text: &str) -> usize {
    text.chars()
        .map(|character| if character == '\t' { 8 } else { 1 })
        .sum()
}

fn tokenize_python(source: &str) -> Vec<Token> {
    let tokens = lex_python(source);
    let mut result = Vec::with_capacity(tokens.len());
    let mut iterator = tokens.into_iter().peekable();
    while let Some(token) = iterator.next() {
        if token.text == "\\" && iterator.peek().is_some_and(Token::is_newline) {
            let mut joined = token;
            joined.text.push('\n');
            iterator.next();
            result.push(joined);
            continue;
        }
        if token.text == "/" && iterator.peek().is_some_and(|next| next.text == "/") {
            let mut joined = token;
            joined.text.push('/');
            iterator.next();
            if iterator.peek().is_some_and(|next| next.text == "=") {
                joined.text.push('=');
                iterator.next();
            }
            result.push(joined);
            continue;
        }
        if token.text == "/" && iterator.peek().is_some_and(|next| next.text == "/=") {
            let mut joined = token;
            joined.text.push_str("/=");
            iterator.next();
            result.push(joined);
            continue;
        }
        result.push(token);
    }
    mark_python_keywords(&mut result);
    result
}

fn is_continuation(token: &Token) -> bool {
    token.text == "\\\n" || token.text == "\\\r\n"
}

fn record_python_fstring_continuation(context: &mut AnalysisContext) {
    if !context.record_tokens {
        return;
    }
    let Some((line, indent)) = context
        .current_function
        .tokens
        .last()
        .map(|token| (token.line, token.indent))
    else {
        return;
    };
    // Keep the physical line for cognitive; NS reads this as a continuation.
    context.current_function.tokens.push(SourceToken {
        text: "\\\n".to_owned(),
        line,
        member_name: true,
        soft_keyword: SoftKeyword::None,
        optional: true,
        ignored_condition: true,
        indent,
        space_before: true,
        formal_end: false,
        jsx_markup: false,
        jsx_child_brace: false,
        jsx_attribute_end: false,
    });
}

fn mark_python_keywords(tokens: &mut [Token]) {
    let mut at_line_start = true;
    let mut delimiter_depth = 0_usize;
    let mut index = 0;
    while index < tokens.len() {
        if tokens[index].is_newline() {
            if delimiter_depth == 0 && !tokens[index].in_string {
                at_line_start = true;
            }
            index += 1;
            continue;
        }
        if tokens[index].is_whitespace() {
            if delimiter_depth == 0
                && !tokens[index].in_string
                && (tokens[index].text.contains('\n') || tokens[index].text.contains('\r'))
            {
                at_line_start = true;
            }
            index += 1;
            continue;
        }
        if tokens[index].is_comment() {
            at_line_start = false;
            index += 1;
            continue;
        }
        if !tokens[index].is_code() || is_continuation(&tokens[index]) {
            index += 1;
            continue;
        }

        let is_case = tokens[index].text == "case";
        let is_match = tokens[index].text == "match";
        let follows_dot =
            previous_code(tokens, index).is_some_and(|previous| tokens[previous].text == ".");
        if is_case || is_match {
            let keyword = !tokens[index].in_string
                && at_line_start
                && delimiter_depth == 0
                && soft_keyword_header(tokens, index);
            if tokens[index].in_string {
                tokens[index].member_name = true;
            } else if keyword {
                tokens[index].member_name = false;
                tokens[index].soft_keyword = if is_match {
                    SoftKeyword::Match
                } else {
                    SoftKeyword::Case
                };
            } else {
                tokens[index].soft_keyword = SoftKeyword::None;
                if is_case || at_line_start || follows_dot {
                    tokens[index].member_name = true;
                }
            }
        } else if follows_dot {
            tokens[index].member_name = true;
        }

        match tokens[index].text.as_str() {
            "(" | "[" | "{" => delimiter_depth += 1,
            ")" | "]" | "}" => delimiter_depth = delimiter_depth.saturating_sub(1),
            _ => {}
        }
        at_line_start = false;
        index += 1;
    }
}

fn soft_keyword_header(tokens: &[Token], index: usize) -> bool {
    let mut depth = 0_usize;
    let mut started = false;
    let mut cursor = index + 1;
    while cursor < tokens.len() {
        let token = &tokens[cursor];
        if token.is_newline() && !token.in_string {
            if depth == 0 {
                return false;
            }
            cursor += 1;
            continue;
        }
        if token.is_newline() {
            cursor += 1;
            continue;
        }
        if token.is_whitespace() || token.is_comment() || !token.is_code() || is_continuation(token)
        {
            cursor += 1;
            continue;
        }
        let text = token.text.as_str();
        if !started && is_soft_keyword_variable_next(text) {
            return false;
        }
        started = true;
        match text {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth = depth.saturating_sub(1),
            ":" if depth == 0 => return true,
            ";" if depth == 0 => return false,
            "def" | "class" if depth == 0 => return false,
            _ => {}
        }
        cursor += 1;
    }
    false
}

fn is_soft_keyword_variable_next(text: &str) -> bool {
    matches!(
        text,
        "=" | "."
            | ":"
            | ","
            | "+="
            | "-="
            | "*="
            | "/="
            | "%="
            | "//="
            | "**="
            | "&="
            | "|="
            | "^="
            | "<<="
            | ">>="
            | ":="
    )
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum TokenRole {
    Code,
    Literal,
    Expression,
}

#[derive(Clone, Copy)]
struct StringStart<'a> {
    prefix: &'a str,
    quote_start: usize,
    interpolated: bool,
    template: bool,
    raw: bool,
}

fn lex_python(source: &str) -> Vec<Token> {
    let mut result = Vec::new();
    let mut position = 0;
    let mut segment_start = 0;
    while position < source.len() {
        if let Some((end, mut tokens)) = lex_string_at(source, position) {
            flush_code(
                source,
                segment_start,
                position,
                &mut result,
                TokenRole::Code,
            );
            result.append(&mut tokens);
            position = end;
            segment_start = position;
            continue;
        }

        let rest = &source[position..];
        let character = rest.chars().next().expect("nonempty remainder");
        if character == '\r' && !rest.starts_with("\r\n") {
            flush_code(
                source,
                segment_start,
                position,
                &mut result,
                TokenRole::Code,
            );
            result.push(Token::with_kind("\r", TokenKind::Whitespace));
            position += 1;
            segment_start = position;
            continue;
        }
        if character == '#' {
            flush_code(
                source,
                segment_start,
                position,
                &mut result,
                TokenRole::Code,
            );
            let end = rest.find(['\r', '\n']).unwrap_or(rest.len());
            result.push(Token::with_kind(&rest[..end], TokenKind::Comment));
            position += end;
            segment_start = position;
            continue;
        }
        if character == '\\' && (rest.starts_with("\\\r\n") || rest.starts_with("\\\n")) {
            flush_code(
                source,
                segment_start,
                position,
                &mut result,
                TokenRole::Code,
            );
            let width = if rest.starts_with("\\\r\n") { 3 } else { 2 };
            push_token(&mut result, source, position, "\\\n", TokenRole::Code);
            position += width;
            segment_start = position;
            continue;
        }
        position += character.len_utf8();
    }
    flush_code(
        source,
        segment_start,
        source.len(),
        &mut result,
        TokenRole::Code,
    );
    result
}

fn lex_string_at(source: &str, position: usize) -> Option<(usize, Vec<Token>)> {
    let start = string_start_at(source, position)?;
    let rest = &source[start.quote_start..];
    let delimiter = if rest.starts_with("\"\"\"") {
        "\"\"\""
    } else if rest.starts_with("'''") {
        "'''"
    } else if rest.starts_with('"') {
        "\""
    } else {
        "'"
    };
    let (end, mut body) = if start.interpolated {
        let (end, body) =
            read_interpolated_string(source, start.quote_start, delimiter, start.raw)?;
        if start.template {
            (end, vec![Token::new(&source[start.quote_start..end])])
        } else {
            (end, body)
        }
    } else {
        let end = quoted_string_end(source, start.quote_start, delimiter, start.raw)?;
        (end, vec![Token::new(&source[start.quote_start..end])])
    };

    let mut result = Vec::with_capacity(body.len() + 1);
    if !start.prefix.is_empty() {
        push_token(&mut result, source, position, start.prefix, TokenRole::Code);
        if let Some(first) = body.first_mut() {
            first.space_before = false;
        }
    } else if let Some(first) = body.first_mut() {
        first.space_before = source[..position]
            .chars()
            .next_back()
            .is_some_and(char::is_whitespace);
    }
    result.append(&mut body);
    Some((end, result))
}

fn string_start_at(source: &str, position: usize) -> Option<StringStart<'_>> {
    let rest = &source[position..];
    let first = rest.chars().next()?;
    if matches!(first, '"' | '\'') {
        return Some(StringStart {
            prefix: "",
            quote_start: position,
            interpolated: false,
            template: false,
            raw: false,
        });
    }
    if !first.is_ascii_alphabetic() {
        return None;
    }
    if position > 0 {
        let previous = source[..position].chars().next_back()?;
        if previous.is_alphanumeric() || matches!(previous, '_' | '$') {
            return None;
        }
    }
    for prefix_len in [2_usize, 1] {
        if prefix_len > rest.len() || !rest.is_char_boundary(prefix_len) {
            continue;
        }
        let prefix = &rest[..prefix_len];
        let after = &rest[prefix_len..];
        if !after.starts_with(['"', '\'']) {
            continue;
        }
        if let Some(interpolated) = python_string_prefix(prefix) {
            return Some(StringStart {
                prefix,
                quote_start: position + prefix_len,
                interpolated,
                template: prefix.bytes().any(|byte| matches!(byte, b't' | b'T')),
                raw: prefix.bytes().any(|byte| matches!(byte, b'r' | b'R')),
            });
        }
    }
    None
}

fn python_string_prefix(prefix: &str) -> Option<bool> {
    const INTERPOLATED: &[&str] = &["f", "fr", "rf", "bf", "fb", "t", "tr", "rt"];
    const PLAIN: &[&str] = &["r", "u", "b", "br", "rb"];
    if INTERPOLATED
        .iter()
        .any(|candidate| prefix.eq_ignore_ascii_case(candidate))
    {
        Some(true)
    } else if PLAIN
        .iter()
        .any(|candidate| prefix.eq_ignore_ascii_case(candidate))
    {
        Some(false)
    } else {
        None
    }
}

fn quoted_string_end(
    source: &str,
    quote_start: usize,
    delimiter: &str,
    raw: bool,
) -> Option<usize> {
    let mut position = quote_start + delimiter.len();
    while position < source.len() {
        if source[position..].starts_with(delimiter) {
            return Some(position + delimiter.len());
        }
        let character = source[position..].chars().next()?;
        if character == '\\' {
            position = after_escape(source, position, raw);
            continue;
        }
        if delimiter.len() == 1 && matches!(character, '\r' | '\n') {
            return None;
        }
        position += character.len_utf8();
    }
    None
}

fn read_interpolated_string(
    source: &str,
    quote_start: usize,
    delimiter: &str,
    raw: bool,
) -> Option<(usize, Vec<Token>)> {
    let body_start = quote_start + delimiter.len();
    let mut position = body_start;
    let mut literal_start = body_start;
    let mut parts = Vec::new();
    let mut saw_field = false;
    while position < source.len() {
        if source[position..].starts_with(delimiter) {
            let end = position + delimiter.len();
            if !saw_field {
                return Some((end, vec![Token::new(&source[quote_start..end])]));
            }
            push_literal(
                &mut parts,
                source,
                literal_start,
                position,
                delimiter,
                TokenRole::Literal,
            );
            if literal_start == position && ends_on_empty_line(&parts) {
                push_empty_literal(&mut parts, delimiter, TokenRole::Literal);
            }
            return Some((end, parts));
        }
        let rest = &source[position..];
        let character = rest.chars().next()?;
        if rest.starts_with("{{") || rest.starts_with("}}") {
            position += 2;
            continue;
        }
        if character == '{' {
            push_literal(
                &mut parts,
                source,
                literal_start,
                position,
                delimiter,
                TokenRole::Literal,
            );
            let (end, mut field) = read_field(source, position + 1, delimiter, raw)?;
            parts.append(&mut field);
            saw_field = true;
            position = end;
            literal_start = position;
            continue;
        }
        if character == '\\' {
            position = after_escape(source, position, raw);
            continue;
        }
        if delimiter.len() == 1 && matches!(character, '\r' | '\n') {
            return None;
        }
        position += character.len_utf8();
    }
    None
}

fn read_field(
    source: &str,
    mut position: usize,
    delimiter: &str,
    raw: bool,
) -> Option<(usize, Vec<Token>)> {
    let mut parts = Vec::new();
    let mut closers = Vec::new();
    let mut segment_start = position;
    while position < source.len() {
        let rest = &source[position..];
        let character = rest.chars().next()?;
        if closers.is_empty() && character == '}' {
            flush_code(
                source,
                segment_start,
                position,
                &mut parts,
                TokenRole::Expression,
            );
            return Some((position + 1, parts));
        }
        if closers.is_empty() && character == ':' {
            flush_code(
                source,
                segment_start,
                position,
                &mut parts,
                TokenRole::Expression,
            );
            push_token(&mut parts, source, position, ":", TokenRole::Expression);
            let (end, mut format) = read_format(source, position + 1, delimiter, raw)?;
            parts.append(&mut format);
            return Some((end, parts));
        }
        if let Some((end, mut string_tokens)) = lex_string_at(source, position) {
            flush_code(
                source,
                segment_start,
                position,
                &mut parts,
                TokenRole::Expression,
            );
            for token in &mut string_tokens {
                apply_token_role(token, TokenRole::Expression);
            }
            parts.append(&mut string_tokens);
            position = end;
            segment_start = position;
            continue;
        }
        if character == '#' {
            flush_code(
                source,
                segment_start,
                position,
                &mut parts,
                TokenRole::Expression,
            );
            let end = rest.find(['\r', '\n']).unwrap_or(rest.len());
            let mut comment = Token::with_kind(&rest[..end], TokenKind::Comment);
            apply_token_role(&mut comment, TokenRole::Expression);
            parts.push(comment);
            position += end;
            segment_start = position;
            continue;
        }
        if matches!(character, '\r' | '\n') {
            flush_code(
                source,
                segment_start,
                position,
                &mut parts,
                TokenRole::Expression,
            );
            let width = if rest.starts_with("\r\n") { 2 } else { 1 };
            let mut newline = Token::newline();
            apply_token_role(&mut newline, TokenRole::Expression);
            parts.push(newline);
            position += width;
            segment_start = position;
            continue;
        }
        if character == '\\' && (rest.starts_with("\\\r\n") || rest.starts_with("\\\n")) {
            flush_code(
                source,
                segment_start,
                position,
                &mut parts,
                TokenRole::Expression,
            );
            let width = if rest.starts_with("\\\r\n") { 3 } else { 2 };
            push_token(&mut parts, source, position, "\\\n", TokenRole::Expression);
            position += width;
            segment_start = position;
            continue;
        }
        if matches!(character, '(' | '[' | '{') {
            flush_code(
                source,
                segment_start,
                position,
                &mut parts,
                TokenRole::Expression,
            );
            push_token(
                &mut parts,
                source,
                position,
                &character.to_string(),
                TokenRole::Expression,
            );
            closers.push(match character {
                '(' => ")",
                '[' => "]",
                '{' => "}",
                _ => unreachable!(),
            });
            position += 1;
            segment_start = position;
            continue;
        }
        if matches!(character, ')' | ']' | '}') {
            flush_code(
                source,
                segment_start,
                position,
                &mut parts,
                TokenRole::Expression,
            );
            let expected = match character {
                ')' => ")",
                ']' => "]",
                '}' => "}",
                _ => unreachable!(),
            };
            if closers.last().copied() != Some(expected) {
                return None;
            }
            closers.pop();
            push_token(
                &mut parts,
                source,
                position,
                &character.to_string(),
                TokenRole::Expression,
            );
            position += 1;
            segment_start = position;
            continue;
        }
        position += character.len_utf8();
    }
    None
}

fn read_format(
    source: &str,
    mut position: usize,
    delimiter: &str,
    raw: bool,
) -> Option<(usize, Vec<Token>)> {
    let mut parts = Vec::new();
    let mut literal_start = position;
    while position < source.len() {
        let rest = &source[position..];
        let character = rest.chars().next()?;
        if character == '}' {
            push_literal(
                &mut parts,
                source,
                literal_start,
                position,
                delimiter,
                TokenRole::Expression,
            );
            return Some((position + 1, parts));
        }
        if character == '{' {
            push_literal(
                &mut parts,
                source,
                literal_start,
                position,
                delimiter,
                TokenRole::Expression,
            );
            push_token(&mut parts, source, position, "{", TokenRole::Expression);
            let (end, mut field) = read_field(source, position + 1, delimiter, raw)?;
            parts.append(&mut field);
            push_token(&mut parts, source, end - 1, "}", TokenRole::Expression);
            position = end;
            literal_start = position;
            continue;
        }
        if character == '\\' {
            position = after_escape(source, position, raw);
            continue;
        }
        position += character.len_utf8();
    }
    None
}

pub(crate) fn flush_code_with_tokenizer(
    source: &str,
    start: usize,
    end: usize,
    output: &mut Vec<Token>,
    tokenize: fn(&str) -> Vec<Token>,
) {
    if start >= end {
        return;
    }
    let mut tokens = tokenize(&source[start..end]);
    if let Some(first) = tokens.first_mut()
        && first.is_code()
        && start > 0
    {
        first.space_before = source[..start]
            .chars()
            .next_back()
            .is_some_and(char::is_whitespace);
    }
    output.append(&mut tokens);
}

fn flush_code(source: &str, start: usize, end: usize, output: &mut Vec<Token>, role: TokenRole) {
    let first_output = output.len();
    flush_code_with_tokenizer(source, start, end, output, tokenize_script);
    for token in &mut output[first_output..] {
        apply_token_role(token, role);
    }
}

fn push_token(output: &mut Vec<Token>, source: &str, position: usize, text: &str, role: TokenRole) {
    let mut token = Token::new(text);
    token.space_before = source[..position]
        .chars()
        .next_back()
        .is_some_and(char::is_whitespace);
    apply_token_role(&mut token, role);
    output.push(token);
}

fn push_literal(
    output: &mut Vec<Token>,
    source: &str,
    start: usize,
    end: usize,
    delimiter: &str,
    role: TokenRole,
) {
    if start >= end {
        return;
    }
    let chunk = &source[start..end];
    let mut text = String::with_capacity(chunk.len() + delimiter.len() * 2);
    text.push_str(delimiter);
    let mut characters = chunk.chars().peekable();
    while let Some(character) = characters.next() {
        if matches!(character, '{' | '}') && characters.peek() == Some(&character) {
            text.push(character);
            characters.next();
        } else {
            text.push(character);
        }
    }
    text.push_str(delimiter);
    let mut token = Token::new(text);
    apply_token_role(&mut token, role);
    output.push(token);
}

fn push_empty_literal(output: &mut Vec<Token>, delimiter: &str, role: TokenRole) {
    let mut text = String::with_capacity(delimiter.len() * 2);
    text.push_str(delimiter);
    text.push_str(delimiter);
    let mut token = Token::new(text);
    apply_token_role(&mut token, role);
    output.push(token);
}

fn apply_token_role(token: &mut Token, role: TokenRole) {
    match role {
        TokenRole::Code => {}
        TokenRole::Literal => token.in_string = true,
        TokenRole::Expression => {
            token.in_string = true;
            token.interpolation_delimiter = true;
        }
    }
}

fn ends_on_empty_line(tokens: &[Token]) -> bool {
    for token in tokens.iter().rev() {
        if token.text == "\n" {
            return true;
        }
        if !token.is_whitespace() {
            return false;
        }
    }
    false
}

fn after_escape(source: &str, position: usize, raw: bool) -> usize {
    let rest = &source[position..];
    if !raw
        && rest.starts_with("\\N{")
        && let Some(end) = rest.find('}')
    {
        return position + end + 1;
    }
    let mut characters = rest.chars();
    let slash = characters.next().expect("escape starts with backslash");
    let Some(next) = characters.next() else {
        return position + slash.len_utf8();
    };
    if matches!(next, '\\' | '\'' | '"' | '\r' | '\n') {
        let mut end = position + slash.len_utf8() + next.len_utf8();
        if next == '\r' && source[end..].starts_with('\n') {
            end += 1;
        }
        end
    } else {
        position + slash.len_utf8()
    }
}
