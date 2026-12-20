use super::common::{
    code_token_count, is_code, matching_delimiter, next_code, parameter_tokens, previous_code,
};
use crate::domain::context::AnalysisContext;
use crate::lex::Token;

#[derive(Clone, Copy, PartialEq, Eq)]
enum BraceDisposition {
    Tracked,
    Ignored,
}

struct Parameter {
    declaration: String,
    name: Option<String>,
}

#[derive(Default)]
struct Parameters {
    items: Vec<Parameter>,
    trailing_comma: bool,
}

struct PendingFunction {
    name: String,
    parameters: Parameters,
    start_line: i64,
    start_index: usize,
    capture_index: usize,
}

struct PendingExpression {
    name: String,
    parameters: Parameters,
    start_line: i64,
    start_index: usize,
    capture_index: usize,
    equals: usize,
    end: usize,
}

fn add_brace_parameter(
    context: &mut AnalysisContext,
    scala: bool,
    declaration: &str,
    name: Option<&str>,
) {
    let folded;
    let declaration =
        if declaration.contains('\n') && crate::lex::is_grouped_type_argument_token(declaration) {
            folded = crate::domain::context::fold_wrapped_type_argument(declaration).0;
            folded.as_str()
        } else {
            declaration
        };
    if scala {
        context.parameter_declaration(declaration, name);
    } else {
        context.parameter(declaration, name);
    }
}

fn start_brace_function(
    context: &mut AnalysisContext,
    scala: bool,
    name: &str,
    tokens: &[Token],
    start_line: i64,
) {
    let declaration_tokens = tokens.iter().filter(|token| token.is_code()).count() as i64;
    let declaration_conditions = tokens
        .iter()
        .filter(|token| {
            token.is_code()
                && context.conditions.contains(&token.text)
                && !token.member_name
                && !token.optional
                && !token.ignored_condition
        })
        .count() as i64;
    context.current_function.token_count -= declaration_tokens;
    context.current_function.cyclomatic_complexity -= declaration_conditions;
    if scala {
        context.start_function_with_tokens_unqualified(name, tokens, start_line);
    } else {
        context.start_function_with_tokens(name, tokens, start_line);
    }
    context.current_function.cyclomatic_complexity += declaration_conditions;
}

#[derive(Default)]
struct KotlinWhenConditions {
    pending_block: bool,
    brace_depth: usize,
    blocks: Vec<usize>,
}

pub fn analyze(
    keyword: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut pending: Option<PendingFunction> = None;
    let mut pending_accessor = None;
    let mut pending_expression = None;
    let mut expression_end = None;
    let mut bodyless_end = None;
    let mut brace_dispositions = Vec::new();
    let mut deferred_function_end = false;
    let scala = context.language_names.iter().any(|name| name == "scala");
    let kotlin = context.language_names.iter().any(|name| name == "kotlin");
    let swift = context.language_names.iter().any(|name| name == "swift");
    let newline_terminated = context
        .language_names
        .iter()
        .any(|name| matches!(name.as_str(), "kotlin" | "swift" | "scala"));
    let mut kotlin_when = KotlinWhenConditions::default();
    let mut index = 0;
    while index < tokens.len() {
        let token = tokens[index].clone();
        let is_semicolon = token.text == ";";
        let expression_boundary = expression_end == Some(index);
        let boundary_processed =
            (kotlin && expression_boundary) || (scala && expression_boundary && is_semicolon);
        let mut processed: Option<Token> = None;
        if expression_boundary {
            if boundary_processed {
                processed = context.process_token(token.clone());
            }
            context.pop_nesting();
            expression_end = None;
        }
        if bodyless_end == Some(index) {
            context.abandon_declaration();
            bodyless_end = None;
        }
        if swift
            && pending_accessor.is_none()
            && matches!(token.text.as_str(), "get" | "set" | "willSet" | "didSet")
            && let Some(body) = next_code(&tokens, index + 1)
            && tokens[body].text == "{"
            && previous_code(&tokens, index)
                .is_some_and(|previous| matches!(tokens[previous].text.as_str(), "{" | "}" | ";"))
        {
            pending_accessor = Some(PendingFunction {
                name: token.text.clone(),
                parameters: Parameters::default(),
                start_line: context.current_line,
                start_index: body,
                capture_index: body,
            });
        }
        if token.text == keyword {
            if (scala || kotlin) && pending.is_none() && pending_expression.is_none() {
                pending_expression = if kotlin {
                    kotlin_expression_declaration(&tokens, index, context.current_line)
                } else {
                    expression_declaration(
                        &tokens,
                        index,
                        newline_terminated,
                        scala,
                        context.current_line,
                    )
                };
            }
            if pending_expression.is_none() && bodyless_end.is_none() {
                bodyless_end = declaration_end(&tokens, index, newline_terminated, scala);
            }
            if pending_expression.is_none()
                && let Some(name_index) = next_code(&tokens, index + 1)
                && is_code(&tokens[name_index])
                && tokens[name_index].text != "("
            {
                let name = declaration_name(&tokens[name_index].text);
                if let Some((open, close)) = declaration_parameter_open(&tokens, name_index) {
                    let parameters_close = if scala {
                        declaration_parameters_close(&tokens, close)
                    } else {
                        Some(close)
                    };
                    if let Some(parameters_close) = parameters_close
                        && declaration_body_open(
                            &tokens,
                            parameters_close,
                            newline_terminated,
                            scala,
                        )
                        .is_some()
                    {
                        pending = Some(PendingFunction {
                            name,
                            parameters: parameters_for_language(
                                &tokens[open + 1..parameters_close],
                                kotlin,
                                scala,
                                swift,
                            ),
                            start_line: context.current_line,
                            start_index: index,
                            capture_index: name_index,
                        });
                    }
                }
            }
        }

        let processed = if boundary_processed {
            processed
        } else {
            context.process_token(token)
        };
        if kotlin && let Some(processed_token) = &processed {
            kotlin_when.process(processed_token, context);
        }
        let actual_line = context.current_line;
        if processed.is_some()
            && pending_expression
                .as_ref()
                .is_some_and(|declaration| declaration.equals == index)
        {
            let declaration = pending_expression.take().expect("pending Scala expression");
            let declaration_tokens = code_token_count(&tokens[declaration.start_index..=index]);
            context.current_line = declaration.start_line;
            start_brace_function(
                context,
                scala,
                &declaration.name,
                &tokens[declaration.capture_index..=index],
                declaration.start_line,
            );
            context.set_declaration_token_count(declaration_tokens);
            let wrapped_blank_lines: i64 = tokens[declaration.start_index..=index]
                .iter()
                .filter(|t| {
                    t.text.contains('\n') && crate::lex::is_grouped_type_argument_token(&t.text)
                })
                .map(|t| {
                    let (_, cont) = crate::domain::context::fold_wrapped_type_argument(&t.text);
                    t.newline_count() - cont
                })
                .sum();
            let opening_line_advance = actual_line - declaration.start_line - wrapped_blank_lines;
            if opening_line_advance > 0 {
                context.current_function.nloc += opening_line_advance;
            }
            context.current_line = actual_line;
            let Parameters {
                items,
                trailing_comma,
            } = declaration.parameters;
            for parameter in items {
                add_brace_parameter(
                    context,
                    scala,
                    &parameter.declaration,
                    parameter.name.as_deref(),
                );
            }
            if trailing_comma {
                context.add_to_long_name(" ,");
            }
            expression_end = Some(declaration.end);
        }
        if let Some(processed) = processed {
            match processed.text.as_str() {
                "{" => {
                    let declaration = pending.take().or_else(|| pending_accessor.take());
                    let ignored = if let Some(declaration) = declaration {
                        let declaration_tokens =
                            code_token_count(&tokens[declaration.start_index..=index]);
                        let actual_line = context.current_line;
                        context.current_line = declaration.start_line;
                        start_brace_function(
                            context,
                            scala,
                            &declaration.name,
                            &tokens[declaration.capture_index..=index],
                            declaration.start_line,
                        );
                        context.set_declaration_token_count(declaration_tokens);
                        let wrapped_blank_lines: i64 = tokens[declaration.start_index..=index]
                            .iter()
                            .filter(|t| {
                                t.text.contains('\n')
                                    && crate::lex::is_grouped_type_argument_token(&t.text)
                            })
                            .map(|t| {
                                let (_, cont) =
                                    crate::domain::context::fold_wrapped_type_argument(&t.text);
                                t.newline_count() - cont
                            })
                            .sum();
                        let opening_line_advance =
                            actual_line - declaration.start_line - wrapped_blank_lines;
                        if opening_line_advance > 0 {
                            context.current_function.nloc += opening_line_advance;
                        }
                        context.current_line = actual_line;
                        let Parameters {
                            items,
                            trailing_comma,
                        } = declaration.parameters;
                        for parameter in items {
                            add_brace_parameter(
                                context,
                                scala,
                                &parameter.declaration,
                                parameter.name.as_deref(),
                            );
                        }
                        if trailing_comma {
                            context.add_to_long_name(" ,");
                        }
                        false
                    } else if is_type_scope_brace(&tokens, index)
                        || (swift && is_computed_property_scope(&tokens, index))
                    {
                        true
                    } else {
                        context.add_bare_nesting();
                        false
                    };
                    brace_dispositions.push(if ignored {
                        BraceDisposition::Ignored
                    } else {
                        BraceDisposition::Tracked
                    });
                }
                "}" => {
                    if brace_dispositions.pop() != Some(BraceDisposition::Ignored) {
                        if scala
                            && next_code(&tokens, index + 1)
                                .is_some_and(|next| tokens[next].text == ";")
                        {
                            deferred_function_end = true;
                        } else {
                            context.pop_nesting();
                        }
                    }
                }
                ";" => {
                    pending = None;
                    pending_accessor = None;
                }
                _ => {}
            }
        }
        if deferred_function_end && is_semicolon {
            context.pop_nesting();
            deferred_function_end = false;
        }
        index += 1;
    }
    if expression_end == Some(tokens.len()) {
        context.pop_nesting();
    }
    Ok(())
}

impl KotlinWhenConditions {
    fn process(&mut self, token: &Token, context: &mut AnalysisContext) {
        let text = token.text.as_str();
        if text == "when" && !token.member_name {
            self.pending_block = true;
        }
        if text == "->" && self.blocks.last() == Some(&self.brace_depth) {
            context.add_condition(1);
        }
        match text {
            "{" => {
                self.brace_depth += 1;
                if self.pending_block {
                    self.blocks.push(self.brace_depth);
                    self.pending_block = false;
                }
            }
            "}" => {
                if self.blocks.last() == Some(&self.brace_depth) {
                    self.blocks.pop();
                    context.add_condition(-1);
                }
                self.brace_depth = self.brace_depth.saturating_sub(1);
            }
            _ => {}
        }
    }
}

fn parameters_for_language(tokens: &[Token], kotlin: bool, scala: bool, swift: bool) -> Parameters {
    if scala {
        return scala_parameters(tokens);
    }
    if swift {
        return swift_parameters(tokens);
    }
    if !kotlin {
        return Parameters {
            items: parameter_tokens(tokens)
                .into_iter()
                .map(|declaration| Parameter {
                    declaration,
                    name: None,
                })
                .collect(),
            trailing_comma: false,
        };
    }
    kotlin_parameters(tokens)
}

fn swift_parameters(tokens: &[Token]) -> Parameters {
    let mut remove = vec![false; tokens.len()];
    let mut parentheses = 0_usize;
    let mut brackets = 0_usize;
    let mut braces = 0_usize;
    let mut angles = 0_usize;
    let mut in_type = false;
    for (index, token) in tokens.iter().enumerate() {
        if !is_code(token) {
            continue;
        }
        let text = token.text.as_str();
        let root = parentheses == 0 && brackets == 0 && braces == 0 && angles == 0;
        if root {
            match text {
                "," => in_type = false,
                ":" => in_type = true,
                "=" if in_type => in_type = false,
                _ => {}
            }
        }
        if in_type && matches!(text, "(" | ")") {
            remove[index] = true;
        }
        match text {
            "(" => parentheses += 1,
            ")" => parentheses = parentheses.saturating_sub(1),
            "[" => brackets += 1,
            "]" => brackets = brackets.saturating_sub(1),
            "{" => braces += 1,
            "}" => braces = braces.saturating_sub(1),
            "<" if in_type => angles += 1,
            ">" if in_type => angles = angles.saturating_sub(1),
            _ => {}
        }
    }
    Parameters {
        items: tokens
            .iter()
            .enumerate()
            .filter(|(index, token)| !remove[*index] && is_code(token))
            .map(|(_, token)| Parameter {
                declaration: token.text.clone(),
                name: None,
            })
            .collect(),
        trailing_comma: false,
    }
}

fn scala_parameters(tokens: &[Token]) -> Parameters {
    let mut result = Parameters::default();
    let mut current = Vec::new();
    let mut depth = 0_usize;
    let mut using = false;
    let mut has_colon = false;
    let mut list_start = true;
    let mut index = 0;
    while index < tokens.len() {
        if !is_code(&tokens[index]) {
            index += 1;
            continue;
        }
        let text = tokens[index].text.as_str();
        let next = next_code(tokens, index + 1);
        if depth == 0 && text == ")" && next.is_some_and(|next| tokens[next].text == "(") {
            push_scala_parameter(&mut result.items, &mut current, using, has_colon);
            using = false;
            has_colon = false;
            list_start = true;
            index = next.expect("parameter list boundary") + 1;
            continue;
        }
        if depth == 0 && text == "," {
            push_scala_parameter(&mut result.items, &mut current, using, has_colon);
            has_colon = false;
            result.trailing_comma = true;
            index += 1;
            continue;
        }
        result.trailing_comma = false;
        if list_start {
            using = text == "using";
            list_start = false;
        }
        if depth == 0 && text == ":" {
            has_colon = true;
        }
        current.push(text.to_owned());
        match text {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth = depth.saturating_sub(1),
            _ => {}
        }
        index += 1;
    }
    push_scala_parameter(&mut result.items, &mut current, using, has_colon);
    result
}

fn push_scala_parameter(
    items: &mut Vec<Parameter>,
    current: &mut Vec<String>,
    using: bool,
    has_colon: bool,
) {
    if current.is_empty() {
        return;
    }
    let declaration = if using && !has_colon {
        "()".to_owned()
    } else {
        current.join(" ")
    };
    items.push(Parameter {
        declaration,
        name: None,
    });
    current.clear();
}

fn kotlin_parameters(tokens: &[Token]) -> Parameters {
    let mut parser = KotlinParameterParser::default();
    for token in tokens.iter().filter(|token| is_code(token)) {
        parser.read(token);
    }
    parser.finish();
    Parameters {
        items: parser.parameters,
        trailing_comma: parser.trailing_comma,
    }
}

#[derive(Default)]
struct KotlinParameterParser {
    parameters: Vec<Parameter>,
    tokens: Vec<String>,
    name: Option<String>,
    comma: Option<usize>,
    angles: Vec<Option<usize>>,
    depth: i64,
    parentheses: usize,
    previous: Option<String>,
    trailing_comma: bool,
}

impl KotlinParameterParser {
    fn read(&mut self, token: &Token) {
        let folded;
        let text = if token.text.contains('\n')
            && crate::lex::is_grouped_type_argument_token(&token.text)
        {
            folded = crate::domain::context::fold_wrapped_type_argument(&token.text).0;
            folded.as_str()
        } else {
            token.text.as_str()
        };
        if text == "(" {
            self.parentheses += 1;
            self.previous = Some(text.to_owned());
            return;
        }
        if text == ")" {
            self.parentheses = self.parentheses.saturating_sub(1);
            self.previous = Some(text.to_owned());
            return;
        }
        self.depth += match text {
            "[" | "{" => 1,
            "]" | "}" => -1,
            _ => 0,
        };
        if self.parentheses == 0 && self.depth == 0 {
            self.read_outer(text);
        }
        self.tokens.push(text.to_owned());
        self.previous = Some(text.to_owned());
    }

    fn read_outer(&mut self, text: &str) {
        match text {
            "<" => self.angles.push(self.comma),
            ">" if !self.angles.is_empty() => {
                self.comma = self.angles.pop().flatten();
            }
            "," => self.comma = Some(self.tokens.len()),
            ":" => {
                if self.tokens.len() > 1 && self.tokens[self.tokens.len() - 2] == "@" {
                    return;
                }
                if self.previous.as_deref() != Some("object")
                    && self.previous.as_deref().is_some_and(is_kotlin_identifier)
                {
                    self.start_parameter(self.previous.clone());
                }
            }
            _ => {}
        }
    }

    fn start_parameter(&mut self, name: Option<String>) {
        if let Some(comma) = self.comma.take() {
            let remaining = self.tokens.split_off(comma + 1);
            let tokens = std::mem::replace(&mut self.tokens, remaining);
            self.add_parameter(&tokens[..comma]);
        }
        self.angles.clear();
        self.name = name;
    }

    fn add_parameter(&mut self, tokens: &[String]) {
        if tokens.is_empty() {
            return;
        }
        let name = self
            .name
            .as_ref()
            .filter(|name| !name.is_empty())
            .cloned()
            .or_else(|| tokens.last().cloned())
            .unwrap_or_default();
        self.parameters.push(Parameter {
            declaration: tokens.join(" "),
            name: Some(name.trim_matches('`').to_owned()),
        });
    }

    fn finish(&mut self) {
        self.trailing_comma = self.previous.as_deref() == Some(",");
        let end = self
            .tokens
            .len()
            .saturating_sub(usize::from(self.trailing_comma));
        let tokens = std::mem::take(&mut self.tokens);
        self.add_parameter(&tokens[..end]);
    }
}

fn is_kotlin_identifier(text: &str) -> bool {
    if text.len() > 2 && text.starts_with('`') && text.ends_with('`') {
        return true;
    }
    let mut characters = text.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    (first.is_alphabetic() || first == '_')
        && characters.all(|character| character.is_alphanumeric() || character == '_')
}

fn is_type_scope_brace(tokens: &[Token], open: usize) -> bool {
    if is_parameterless_expression_scope(tokens, open) {
        return true;
    }
    let mut cursor = open;
    for _ in 0..32 {
        let Some(previous) = previous_code(tokens, cursor) else {
            return false;
        };
        match tokens[previous].text.as_str() {
            "class" | "trait" | "object" | "protocol" | "interface" | "impl" | "struct"
            | "enum" | "union" | "namespace" | "mod" => return true,
            ";" | "{" | "}" => return false,
            _ => cursor = previous,
        }
    }
    false
}

fn is_computed_property_scope(tokens: &[Token], open: usize) -> bool {
    let mut cursor = open;
    for _ in 0..32 {
        let Some(previous) = previous_code(tokens, cursor) else {
            return false;
        };
        match tokens[previous].text.as_str() {
            "var" | "let" => return true,
            "=" | ";" | "{" | "}" => return false,
            _ => cursor = previous,
        }
    }
    false
}

fn is_parameterless_expression_scope(tokens: &[Token], open: usize) -> bool {
    let Some(equal) = previous_code(tokens, open) else {
        return false;
    };
    if tokens[equal].text != "=" {
        return false;
    }
    let Some(name) = previous_code(tokens, equal) else {
        return false;
    };
    if !is_declaration_name(&tokens[name].text) {
        return false;
    }
    let Some(keyword) = previous_code(tokens, name) else {
        return false;
    };
    tokens[keyword].text == "def"
}

fn declaration_parameter_open(tokens: &[Token], name: usize) -> Option<(usize, usize)> {
    let mut open = next_code(tokens, name + 1)?;
    if tokens[open].text == "[" {
        let type_close = matching_delimiter(tokens, open, "[", "]")?;
        open = next_code(tokens, type_close + 1)?;
    }
    if tokens[open].text != "(" {
        return None;
    }
    let close = matching_delimiter(tokens, open, "(", ")")?;
    Some((open, close))
}

fn declaration_parameters_close(tokens: &[Token], mut close: usize) -> Option<usize> {
    loop {
        let Some(next) = next_code(tokens, close + 1) else {
            return Some(close);
        };
        if tokens[next].text != "(" {
            return Some(close);
        }
        close = matching_delimiter(tokens, next, "(", ")")?;
    }
}

fn expression_declaration(
    tokens: &[Token],
    keyword: usize,
    newline_terminated: bool,
    scala: bool,
    start_line: i64,
) -> Option<PendingExpression> {
    if !newline_terminated {
        return None;
    }
    let name_index = next_code(tokens, keyword + 1)?;
    if !is_code(&tokens[name_index]) || !valid_declaration_name(&tokens[name_index].text, scala) {
        return None;
    }
    let (open, close) = declaration_parameter_open(tokens, name_index)?;
    let parameters_close = if scala {
        declaration_parameters_close(tokens, close)?
    } else {
        close
    };
    if declaration_body_open(tokens, parameters_close, newline_terminated, scala).is_some() {
        return None;
    }
    let end = declaration_line_end_for(tokens, parameters_close + 1, scala).unwrap_or(tokens.len());
    let mut depth = 0_usize;
    let mut equals = None;
    for (index, token) in tokens
        .iter()
        .enumerate()
        .take(end)
        .skip(parameters_close + 1)
    {
        if !is_code(token) {
            continue;
        }
        match token.text.as_str() {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth = depth.saturating_sub(1),
            "=" if depth == 0 => {
                equals = Some(index);
                break;
            }
            _ => {}
        }
    }
    let equals = equals?;
    let body = next_code(tokens, equals + 1)?;
    if body >= end || tokens[body].text == "{" {
        return None;
    }
    Some(PendingExpression {
        name: declaration_name(&tokens[name_index].text),
        parameters: parameters_for_language(
            &tokens[open + 1..parameters_close],
            false,
            scala,
            false,
        ),
        start_line,
        start_index: keyword,
        capture_index: name_index,
        equals,
        end,
    })
}

fn kotlin_expression_declaration(
    tokens: &[Token],
    keyword: usize,
    start_line: i64,
) -> Option<PendingExpression> {
    let name_index = next_code(tokens, keyword + 1)?;
    if !is_code(&tokens[name_index]) || !is_declaration_name(&tokens[name_index].text) {
        return None;
    }
    let open = next_code(tokens, name_index + 1)?;
    if tokens[open].text != "(" {
        return None;
    }
    let close = matching_delimiter(tokens, open, "(", ")")?;
    let equals = kotlin_expression_equals(tokens, close)?;
    let end = kotlin_expression_end(tokens, equals);
    let body = next_code(tokens, equals + 1)?;
    if body >= end {
        return None;
    }
    Some(PendingExpression {
        name: tokens[name_index].text.clone(),
        parameters: parameters_for_language(&tokens[open + 1..close], true, false, false),
        start_line,
        start_index: keyword,
        capture_index: name_index,
        equals,
        end,
    })
}

fn kotlin_expression_equals(tokens: &[Token], close: usize) -> Option<usize> {
    let mut parentheses = 0_usize;
    let mut brackets = 0_usize;
    let mut braces = 0_usize;
    let mut angles = 0_usize;
    for index in close + 1..tokens.len() {
        if !is_code(&tokens[index]) {
            continue;
        }
        let text = tokens[index].text.as_str();
        let at_root = parentheses == 0 && brackets == 0 && braces == 0 && angles == 0;
        if at_root && text == "=" {
            return Some(index);
        }
        let class_reference = text == "class"
            && previous_code(tokens, index).is_some_and(|previous| tokens[previous].text == "::");
        if at_root
            && !class_reference
            && matches!(
                text,
                "fun" | "class" | "interface" | "val" | "var" | ";" | "{" | "}"
            )
        {
            return None;
        }
        match text {
            "(" => parentheses += 1,
            ")" => parentheses = parentheses.saturating_sub(1),
            "[" => brackets += 1,
            "]" => brackets = brackets.saturating_sub(1),
            "{" => braces += 1,
            "}" => braces = braces.saturating_sub(1),
            "<" => angles += 1,
            ">" => angles = angles.saturating_sub(1),
            _ => {}
        }
    }
    None
}

fn kotlin_expression_end(tokens: &[Token], equals: usize) -> usize {
    let mut parentheses = 0_usize;
    let mut brackets = 0_usize;
    let mut braces = 0_usize;
    let mut previous: Option<usize> = None;
    for index in equals + 1..tokens.len() {
        if !is_code(&tokens[index]) {
            continue;
        }
        let text = tokens[index].text.as_str();
        let at_root = parentheses == 0 && brackets == 0 && braces == 0;
        if at_root && text == "}" {
            return index;
        }
        let class_reference =
            text == "class" && previous.is_some_and(|previous| tokens[previous].text == "::");
        if at_root
            && !class_reference
            && matches!(text, "fun" | "class" | "interface" | "val" | "var")
        {
            return index;
        }
        match text {
            "(" => parentheses += 1,
            ")" => parentheses = parentheses.saturating_sub(1),
            "[" => brackets += 1,
            "]" => brackets = brackets.saturating_sub(1),
            "{" => braces += 1,
            "}" => braces = braces.saturating_sub(1),
            _ => {}
        }
        previous = Some(index);
    }
    tokens.len()
}

fn declaration_body_open(
    tokens: &[Token],
    close: usize,
    newline_terminated: bool,
    scala: bool,
) -> Option<usize> {
    if !newline_terminated {
        return function_body_open(tokens, close);
    }
    let end = declaration_line_end_for(tokens, close + 1, scala)
        .unwrap_or_else(|| tokens.len().saturating_sub(1));
    function_body_open(&tokens[..=end], close)
}

fn declaration_end(
    tokens: &[Token],
    keyword: usize,
    newline_terminated: bool,
    scala: bool,
) -> Option<usize> {
    let name_index = next_code(tokens, keyword + 1)?;
    if !is_code(&tokens[name_index]) || !valid_declaration_name(&tokens[name_index].text, scala) {
        return None;
    }
    let after_name = next_code(tokens, name_index + 1)?;
    if matches!(tokens[after_name].text.as_str(), "(" | "[") {
        let (_, close) = declaration_parameter_open(tokens, name_index)?;
        let parameters_close = if scala {
            declaration_parameters_close(tokens, close)?
        } else {
            close
        };
        if declaration_body_open(tokens, parameters_close, newline_terminated, scala).is_some() {
            return None;
        }
        return declaration_line_end_for(tokens, parameters_close + 1, scala);
    }
    if !newline_terminated {
        return None;
    }
    let line_end = declaration_line_end_for(tokens, name_index + 1, scala);
    let end = line_end.unwrap_or_else(|| tokens.len().saturating_sub(1));
    let mut index = name_index + 1;
    while index < end {
        if tokens[index].text == "="
            && let Some(body) = next_code(tokens, index + 1)
            && body < end
            && tokens[body].text == "{"
        {
            return Some(body);
        }
        index += 1;
    }
    line_end
}

fn declaration_line_end_for(tokens: &[Token], index: usize, scala: bool) -> Option<usize> {
    if scala {
        scala_declaration_line_end(tokens, index)
    } else {
        declaration_line_end(tokens, index)
    }
}

fn scala_declaration_line_end(tokens: &[Token], mut index: usize) -> Option<usize> {
    let mut parentheses = 0_usize;
    let mut brackets = 0_usize;
    let mut braces = 0_usize;
    let mut previous = None;
    let mut previous2 = None;
    let mut conditions: Vec<(usize, String)> = Vec::new();
    let mut after_condition: Option<String> = None;
    let mut open_dos = 0_usize;
    let mut type_complete = false;
    let mut in_body = false;
    while index < tokens.len() {
        let token = &tokens[index];
        if token.is_newline() && parentheses == 0 && brackets == 0 && braces == 0 {
            let Some(next) = next_code(tokens, index + 1) else {
                return Some(index);
            };
            let next_text = tokens[next].text.as_str();
            let blank_line = tokens[index + 1..next]
                .iter()
                .filter(|token| token.is_newline())
                .count()
                > 1;
            let continues = if in_body {
                scala_expression_continues(
                    tokens,
                    previous,
                    previous2,
                    next,
                    after_condition.as_deref(),
                    open_dos,
                    blank_line,
                )
            } else {
                !(type_complete
                    && scala_identifier(next_text)
                    && !matches!(next_text, "with" | "match" | "forSome"))
            };
            if !continues {
                return Some(index);
            }
        }
        if is_code(token) {
            let text = token.text.as_str();
            if !in_body && text == "=" && parentheses == 0 && brackets == 0 && braces == 0 {
                in_body = true;
            }
            match text {
                "(" => {
                    if let Some(previous) = previous {
                        let previous_text = tokens[previous].text.as_str();
                        if matches!(previous_text, "if" | "while" | "for") {
                            if previous_text == "while" && open_dos > 0 {
                                open_dos -= 1;
                            } else {
                                conditions.push((parentheses, previous_text.to_owned()));
                            }
                        }
                    }
                    parentheses += 1;
                }
                ")" => {
                    parentheses = parentheses.saturating_sub(1);
                    after_condition = None;
                    if conditions
                        .last()
                        .is_some_and(|(depth, _)| *depth == parentheses)
                    {
                        after_condition = conditions.pop().map(|(_, keyword)| keyword);
                    }
                }
                "[" => brackets += 1,
                "]" => brackets = brackets.saturating_sub(1),
                "{" => {
                    if previous.is_some_and(|previous| tokens[previous].text == "for") {
                        after_condition = Some("for".to_owned());
                    }
                    braces += 1;
                }
                "}" => {
                    if braces > 0 {
                        braces -= 1;
                    } else {
                        return Some(index);
                    }
                }
                ";" if parentheses == 0 && brackets == 0 && braces == 0 && open_dos == 0 => {
                    return Some(index);
                }
                "do" if !previous.is_some_and(|previous| {
                    tokens[previous].text == ")"
                        && matches!(after_condition.as_deref(), Some("while" | "for"))
                }) =>
                {
                    open_dos += 1;
                }
                _ => {}
            }
            if !in_body && parentheses == 0 && brackets == 0 && braces == 0 {
                if matches!(
                    text,
                    ";" | "}" | "def" | "val" | "var" | "class" | "object" | "trait" | "import"
                ) {
                    return Some(index);
                }
                if scala_identifier(text) {
                    type_complete = !type_complete;
                }
            }
            previous2 = previous;
            previous = Some(index);
        }
        index += 1;
    }
    None
}

fn scala_expression_continues(
    tokens: &[Token],
    previous: Option<usize>,
    previous2: Option<usize>,
    next: usize,
    after_condition: Option<&str>,
    open_dos: usize,
    blank_line: bool,
) -> bool {
    let next_text = tokens[next].text.as_str();
    if matches!(
        next_text,
        "." | "{" | "else" | "catch" | "finally" | "match" | "with" | "yield"
    ) {
        return !(next_text == "{"
            && (blank_line || previous.is_some_and(|previous| tokens[previous].text == "}")));
    }
    let Some(previous) = previous else {
        return false;
    };
    let previous_text = tokens[previous].text.as_str();
    let previous2_text = previous2.map(|index| tokens[index].text.as_str());
    if previous2_text != Some(".")
        && (matches!(
            previous_text,
            "&&" | "||"
                | "+"
                | "-"
                | "*"
                | "/"
                | "%"
                | "++"
                | "::"
                | "=="
                | "!="
                | "=>"
                | "<="
                | ">="
                | "<"
                | "<<"
                | ">"
                | ">>"
                | ">>>"
                | "|"
                | "&"
                | "^"
                | "->"
                | "="
                | "+="
                | "-="
                | ":"
                | ","
                | "."
                | "else"
                | "then"
                | "do"
                | "yield"
                | "try"
                | "finally"
                | "match"
                | "catch"
                | "new"
                | "throw"
        ) || previous_text.starts_with('#'))
    {
        return true;
    }
    if previous_text == ">" && previous2_text == Some(">") {
        return true;
    }
    if matches!(previous_text, ")" | "}") && after_condition.is_some() {
        return true;
    }
    next_text == "while" && open_dos > 0
}

fn scala_identifier(text: &str) -> bool {
    text.starts_with('`')
        || text.chars().next().is_some_and(|character| {
            character.is_alphabetic() || character == '_' || character.is_ascii_digit()
        })
}

fn declaration_line_end(tokens: &[Token], mut index: usize) -> Option<usize> {
    let mut parentheses = 0_usize;
    let mut brackets = 0_usize;
    let mut braces = 0_usize;
    while index < tokens.len() {
        let token = &tokens[index];
        if token.is_newline() && parentheses == 0 && brackets == 0 && braces == 0 {
            return Some(index);
        }
        if is_code(token) {
            match token.text.as_str() {
                "(" => parentheses += 1,
                ")" => parentheses = parentheses.saturating_sub(1),
                "[" => brackets += 1,
                "]" => brackets = brackets.saturating_sub(1),
                "{" => braces += 1,
                "}" if braces > 0 => braces -= 1,
                "}" | ";" if parentheses == 0 && brackets == 0 => return Some(index),
                _ => {}
            }
        }
        index += 1;
    }
    None
}

fn is_declaration_name(text: &str) -> bool {
    text.chars()
        .next()
        .is_some_and(|character| character.is_alphabetic() || matches!(character, '_' | '`'))
}

fn valid_declaration_name(text: &str, scala: bool) -> bool {
    is_declaration_name(text)
        || (scala
            && !text.is_empty()
            && text
                .chars()
                .all(|character| "!#%&*+-/:<=>?@\\^|~".contains(character)))
}

fn declaration_name(text: &str) -> String {
    if text.len() >= 2 && text.starts_with('`') && text.ends_with('`') {
        text[1..text.len() - 1].to_owned()
    } else {
        text.to_owned()
    }
}

pub(crate) fn function_body_open(tokens: &[Token], close: usize) -> Option<usize> {
    let mut index = next_code(tokens, close + 1)?;
    let mut parentheses = 0usize;
    let mut brackets = 0usize;
    let mut angles = 0usize;
    while index < tokens.len() {
        if !is_code(&tokens[index]) {
            index += 1;
            continue;
        }
        match tokens[index].text.as_str() {
            "{" if parentheses == 0 && brackets == 0 && angles == 0 => return Some(index),
            ";" | "}" => return None,
            "(" => parentheses += 1,
            ")" => parentheses = parentheses.saturating_sub(1),
            "[" => brackets += 1,
            "]" => brackets = brackets.saturating_sub(1),
            "<" => angles += 1,
            ">" => angles = angles.saturating_sub(1),
            _ => {}
        }
        index += 1;
    }
    None
}
