use super::brace::function_body_open;
use super::common::{is_code, matching_delimiter, next_code, previous_code};
use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{
    is_packed_type_argument, tokenize_javascript, tokenize_tsx, Token, TokenKind,
};
use std::collections::BTreeSet;

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["js", "cjs", "mjs"],
    language_names: &["javascript", "js"],
    conditions: &["if", "for", "while", "catch", "&&", "||", "??", "case", "?"],
    tokenize: tokenize_javascript,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

pub static TYPESCRIPT_SPEC: ReaderSpec = ReaderSpec {
    extensions: &["ts"],
    language_names: &["typescript", "ts"],
    conditions: &["if", "for", "while", "catch", "&&", "||", "??", "case", "?"],
    tokenize: tokenize_javascript,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

pub static TSX_SPEC: ReaderSpec = ReaderSpec {
    extensions: &["tsx", "jsx"],
    language_names: &["tsx", "jsx"],
    conditions: &["if", "for", "while", "catch", "&&", "||", "??", "case", "?"],
    tokenize: tokenize_tsx,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

#[derive(Default)]
struct ParameterList {
    full: Vec<String>,
    display: Vec<String>,
    defaults: i64,
    conditions: i64,
    legacy: Option<Vec<String>>,
}

struct PendingFunction {
    name: String,
    open: usize,
    parameters_end: usize,
    body_open: usize,
    parameters: ParameterList,
    start_line: i64,
    optimistic_owner: bool,
    bodyless_end: Option<usize>,
}

struct PendingArrow {
    name: String,
    open: usize,
    parameters_end: usize,
    arrow: usize,
    body: ArrowBody,
    parameters: ParameterList,
    start_line: i64,
    branch: bool,
    property: bool,
}

struct FormalEnd {
    close: usize,
    name: String,
    start_line: i64,
    depth: usize,
}

struct PendingSingleArrow {
    name: String,
    parameter: String,
    body_start: usize,
    start_line: i64,
    branch: bool,
    early: bool,
}

#[derive(Clone, Copy)]
enum ArrowBody {
    Block(usize),
    Expression,
}

struct ExpressionArrow {
    depth: usize,
    braces: usize,
    angles: usize,
    block_body: bool,
    arrow_seen: bool,
    runtime_arrow: usize,
    anonymous: bool,
    branch: bool,
    ternary_depth: usize,
    start: usize,
}

#[derive(Default)]
struct ImpliedState {
    groups: usize,
    object_braces: Vec<bool>,
    last_closed_object: bool,
    previous: Option<usize>,
    before_previous: Option<usize>,
    line_break: bool,
    head_pending: bool,
    head_depth: Option<usize>,
    body_pending: bool,
}

impl ImpliedState {
    fn should_end(&self, tokens: &[Token], index: usize) -> bool {
        let token = &tokens[index];
        if !is_code(token) || token.text.trim().is_empty() || token.text == ";" {
            return false;
        }
        let Some(previous) = self.previous else {
            return false;
        };
        let previous_token = &tokens[previous];
        if matches!(
            previous_token.text.as_str(),
            "var" | "let" | "const" | "case" | "function" | "class" | "extends"
        ) {
            return false;
        }
        let restricted = matches!(
            previous_token.text.as_str(),
            "return" | "break" | "continue" | "yield"
        );
        if !restricted
            && !can_end_expression(previous_token)
            && !implied_type_end(tokens, previous)
        {
            return false;
        }
        if self.groups > 0
            || self.head_pending
            || self.head_depth.is_some()
            || self.body_pending
            || self.object_braces.last().copied().unwrap_or(false)
            || self.before_previous.is_some_and(|previous| {
                matches!(tokens[previous].text.as_str(), "." | "?.")
            })
        {
            return false;
        }
        let close = token.text == "}";
        if close && previous_token.text == "}" && !self.last_closed_object {
            return false;
        }
        if !close && (!self.line_break || !starts_statement(token)) {
            return false;
        }
        !matches!(token.text.as_str(), "else" | "catch" | "finally")
    }

    fn update(&mut self, tokens: &[Token], index: usize) {
        let token = &tokens[index];
        let text = token.text.as_str();
        let code = is_code(token) && !token.text.trim().is_empty();
        if code {
            if self.body_pending {
                if text == "{" {
                    self.body_pending = false;
                    self.head_pending = false;
                    self.head_depth = None;
                } else if !matches!(text, ";" | "}") {
                    self.body_pending = false;
                }
            }
            if self.head_pending && text == "(" {
                self.head_depth = Some(self.groups);
                self.head_pending = false;
            }
            if self.groups == 0
                && !self.object_braces.last().copied().unwrap_or(false)
                && !token.member_name
            {
                match text {
                    "if" | "for" | "while" | "with" | "switch" | "catch" | "function"
                    | "class" => {
                        self.head_pending = true;
                        self.body_pending = false;
                    }
                    "else" | "do" | "try" | "finally" => {
                        self.body_pending = true;
                        self.head_pending = false;
                        self.head_depth = None;
                    }
                    _ => {}
                }
            }
            match text {
                "(" | "[" => self.groups += 1,
                ")" | "]" => {
                    self.groups = self.groups.saturating_sub(1);
                    if self.head_depth == Some(self.groups) {
                        self.head_depth = None;
                        self.body_pending = true;
                    }
                }
                "{" => {
                    let object = is_object_literal_open(tokens, index);
                    self.object_braces.push(object);
                    if !object {
                        self.body_pending = false;
                        self.head_pending = false;
                        self.head_depth = None;
                    }
                }
                "}" => {
                    self.last_closed_object = self.object_braces.pop().unwrap_or(false);
                }
                ";" if self.groups == 0 => {
                    self.head_pending = false;
                    self.head_depth = None;
                    self.body_pending = false;
                }
                _ => {}
            }
            self.before_previous = self.previous;
            self.previous = Some(index);
        }
        if token.is_newline() || token.newline_count() > 0 {
            self.line_break = true;
        } else if code {
            self.line_break = false;
        }
    }
}

fn implied_type_end(tokens: &[Token], index: usize) -> bool {
    if is_packed_type_argument(&tokens[index]) {
        return true;
    }
    if tokens[index].text != ">" {
        return false;
    }
    matching_type_argument_open(tokens, index)
        .is_some_and(|open| is_type_argument_open(tokens, open))
}

fn implied_semicolon_indices(tokens: &[Token]) -> BTreeSet<usize> {
    let mut indices = BTreeSet::new();
    let mut state = ImpliedState::default();
    for index in 0..tokens.len() {
        if state.should_end(tokens, index) {
            indices.insert(index);
        }
        state.update(tokens, index);
    }
    indices
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut pending_function: Option<PendingFunction> = None;
    let mut pending_bodyless: Option<PendingFunction> = None;
    let mut pending_arrow: Option<PendingArrow> = None;
    let mut pending_anonymous_block: Option<PendingArrow> = None;
    let mut pending_anonymous_expression: Option<PendingArrow> = None;
    let mut pending_single: Option<PendingSingleArrow> = None;
    let mut awaiting_body: Option<usize> = None;
    let mut expression_arrow: Option<ExpressionArrow> = None;
    let mut expression_arrow_stack = Vec::new();
    let mut formal_ends = Vec::new();
    let mut type_only_end = None;
    let mut return_type_conditions = None;
    let mut brace_dispositions = Vec::new();
    let mut function_keyword_line = 1_i64;
    let mut binding_defaults_handled = BTreeSet::new();
    let mut type_annotation_indices = BTreeSet::new();
    let method_name_indices = keyword_method_name_indices(&tokens);

    let implied_semicolons = context
        .record_tokens
        .then(|| implied_semicolon_indices(&tokens));
    for index in 0..tokens.len() {
        if pending_bodyless
            .as_ref()
            .is_some_and(|declaration| declaration.bodyless_end == Some(index))
        {
            context.abandon_declaration();
            pending_bodyless = None;
            return_type_conditions = None;
        }
        if implied_semicolons
            .as_ref()
            .is_some_and(|indices| indices.contains(&index))
        {
            context.record_implied_semicolon();
        }
        let token = &tokens[index];
        let mut marked_token;
        let token = if method_name_indices.contains(&index) {
            marked_token = token.clone();
            marked_token.member_name = true;
            &marked_token
        } else {
            token
        };
        if pending_anonymous_expression.as_ref().is_some_and(|declaration| {
            next_code(&tokens, declaration.arrow + 1).is_some_and(|body_start| {
                index > body_start && is_code(token) && !token.text.trim().is_empty()
            })
        }) {
            let declaration = pending_anonymous_expression
                .take()
                .expect("pending anonymous expression arrow");
            start_anonymous_expression_arrow(
                declaration,
                &tokens,
                context,
                &mut expression_arrow,
                &mut expression_arrow_stack,
            );
        }
        if return_type_conditions.is_some_and(|(_, end)| index > end) {
            return_type_conditions = None;
        }
        if return_type_conditions.is_none() {
            if let Some(range) = return_type_condition_range(&tokens, index)
                .or_else(|| declaration_return_type_condition_range(&tokens, index))
            {
                type_annotation_indices.extend(range.0..=range.1);
                return_type_conditions = Some(range);
            }
        }
        let in_return_type = return_type_conditions
            .is_some_and(|(start, end)| index >= start && index <= end);
        if matches!(token.text.as_str(), "const" | "let" | "var" | "catch" | "for") {
            if let Some((open, defaults)) = declaration_binding_defaults(&tokens, index) {
                binding_defaults_handled.insert(open);
                context.add_condition(defaults);
            }
        }
        if matches!(token.text.as_str(), "{" | "[") && !binding_defaults_handled.contains(&index) {
            if let Some(defaults) = assignment_binding_defaults(&tokens, index) {
                context.add_condition(defaults);
            }
        }
        let followed_by_jsx_attribute_end = token.is_code()
            && next_code(&tokens, index + 1).is_some_and(|next| {
                tokens[next].kind == TokenKind::JsxAttributeEnd
            });
        let jsx_attribute_end = token.kind == TokenKind::JsxAttributeEnd;
        if context.newline
            && type_only_end.is_none()
            && is_code(token)
            && !token.text.trim().is_empty()
        {
            let finish = expression_arrow.as_ref().is_some_and(|state| {
                state.arrow_seen
                    && state.depth == 0
                    && previous_code(&tokens, index).is_some_and(|previous| {
                        can_end_expression(&tokens[previous])
                            || is_assertion_type_end(&tokens, previous)
                            || is_type_argument_end(&tokens, previous)
                    })
                    && starts_statement(token)
            });
            if finish {
                finish_expression_arrow(
                    context,
                    &mut expression_arrow,
                    &mut expression_arrow_stack,
                );
            }
        }
        if type_only_end.is_none() && !in_return_type {
            if let Some(end) = type_only_region(&tokens, index) {
                type_only_end = Some(end);
                pending_function = None;
                pending_arrow = None;
                pending_anonymous_block = None;
                pending_single = None;
            }
        }
        if let Some(end) = type_only_end {
            let finish_at_region_end = end == index
                && !next_code(&tokens, index + 1)
                    .is_some_and(|next| tokens[next].text == ";")
                && !followed_by_type_argument_close(&tokens, index)
                && expression_arrow.as_ref().is_some_and(|state| {
                    state.arrow_seen
                        && state.depth == 0
                        && (matches!(token.text.as_str(), "}" | ";") || token.is_newline())
                });
            let _ = context.process_token_ref(token);
            if end == index {
                if finish_at_region_end {
                    finish_expression_arrow(
                        context,
                        &mut expression_arrow,
                        &mut expression_arrow_stack,
                    );
                }
                context.abandon_declaration();
                type_only_end = None;
            }
            continue;
        }
        if token.text == "function" && pending_bodyless.is_none() {
            function_keyword_line = context.current_line;
            pending_function = javascript_declaration(&tokens, index, context.current_line);
            if let Some(declaration) = &pending_function {
                record_parameter_type_annotations(
                    &tokens,
                    declaration.open,
                    declaration.parameters_end,
                    &mut type_annotation_indices,
                );
                record_bodyless_return_type(
                    &tokens,
                    declaration,
                    &mut type_annotation_indices,
                    &mut return_type_conditions,
                );
            }
        }
        if token.text == "("
            && pending_arrow.is_none()
            && pending_bodyless.is_none()
            && !type_annotation_indices.contains(&index)
        {
            pending_arrow = parenthesized_arrow(&tokens, index, context.current_line);
            if pending_arrow.is_none() && pending_function.is_none() {
                if matches!(
                    context.current_function.name.as_str(),
                    "*global*" | "(component)"
                ) {
                    pending_function =
                        javascript_method_declaration(&tokens, index, context.current_line);
                } else if context.language_names.iter().any(|name| {
                    matches!(name.as_str(), "javascript" | "js" | "typescript" | "ts" | "tsx" | "jsx")
                }) {
                    if let Some(declaration) =
                        javascript_method_declaration(&tokens, index, context.current_line)
                    {
                        if nested_method_scope(&tokens, declaration.body_open)
                            && nested_method_member(&tokens, index)
                            && nested_method_body(
                                &tokens,
                                declaration.parameters_end,
                                declaration.body_open,
                            )
                        {
                            pending_function = Some(declaration);
                        }
                    }
                }
                if pending_function.is_none() {
                    pending_arrow =
                        anonymous_arrow_declaration(&tokens, index, context.current_line);
                }
            }
            if let Some(declaration) = &pending_function {
                record_parameter_type_annotations(
                    &tokens,
                    declaration.open,
                    declaration.parameters_end,
                    &mut type_annotation_indices,
                );
                record_bodyless_return_type(
                    &tokens,
                    declaration,
                    &mut type_annotation_indices,
                    &mut return_type_conditions,
                );
            }
            if let Some(declaration) = &pending_arrow {
                record_parameter_type_annotations(
                    &tokens,
                    declaration.open,
                    declaration.parameters_end,
                    &mut type_annotation_indices,
                );
            }
        }
        let active_runtime_arrow = expression_arrow
            .as_ref()
            .is_some_and(|state| index == state.runtime_arrow);
        if token.text == "=>"
            && pending_arrow.is_none()
            && !active_runtime_arrow
            && !type_annotation_indices.contains(&index)
        {
            pending_single =
                single_arrow(&tokens, index, context.current_line, expression_arrow.is_none());
        }

        let finish_before_close = !followed_by_jsx_attribute_end
            && expression_arrow.as_ref().is_some_and(|state| {
                state.arrow_seen
                    && state.depth == 0
                    && state.angles == 0
                    && state.anonymous
                    && (matches!(token.text.as_str(), ")" | "]")
                        || (token.text == "," && !inside_angle_brackets(&tokens, index)))
            });
        let finish_after_comma = expression_arrow.as_ref().is_some_and(|state| {
            !state.anonymous
                && state.arrow_seen
                && state.depth == 0
                && state.angles == 0
                && token.text == ","
                && !inside_angle_brackets(&tokens, index)
        });
        let finish_branch_colon = expression_arrow.as_ref().is_some_and(|state| {
            state.branch
                && state.arrow_seen
                && state.depth == 0
                && state.ternary_depth <= 1
                && token.text == ":"
                && is_ternary_colon(&tokens, index)
        });
        let finish_branch_semicolon = !jsx_attribute_end
            && expression_arrow.as_ref().is_some_and(|state| {
                state.branch && state.arrow_seen && state.depth == 0 && token.text == ";"
            });
        let finish_multiline_type_argument = expression_arrow.as_ref().is_some_and(|state| {
            !state.anonymous
                && state.arrow_seen
                && state.depth == 0
                && state.angles > 0
                && token.text == ">"
                && multiline_type_argument_close(&tokens, index)
                && type_argument_close_before_call(&tokens, index)
        });
        if finish_before_close
            || finish_branch_colon
            || finish_branch_semicolon
            || finish_multiline_type_argument
        {
            finish_expression_arrow(
                context,
                &mut expression_arrow,
                &mut expression_arrow_stack,
            );
        }

        if pending_single
            .as_ref()
            .is_some_and(|declaration| {
                declaration.body_start == index
                    && (declaration.branch
                        || (declaration.name == "(anonymous)" && declaration.early))
                    && tokens[index].text != "{"
                    && !(declaration.name == "(anonymous)"
                        && declaration.early
                        && tokens[index].kind != TokenKind::JsxMarkup
                        && single_arrow_multiline_end(&tokens, index))
            })
        {
            let declaration = pending_single.take().expect("pending single-parameter arrow");
            let single_line = context.current_line;
            context.current_line = declaration.start_line;
            context.start_function_unqualified(&declaration.name);
            context.current_line = single_line;
            context.current_function.full_parameters.push(declaration.parameter);
            start_expression_arrow(
                &mut expression_arrow,
                &mut expression_arrow_stack,
                ExpressionArrow {
                    depth: 0,
                    braces: 0,
                    angles: 0,
                    block_body: block_arrow_body(&tokens, index),
                    arrow_seen: true,
                    runtime_arrow: index,
                    anonymous: declaration.name == "(anonymous)",
                    branch: declaration.branch,
                    ternary_depth: usize::from(declaration.branch),
                    start: index,
                },
            );
        }

        let ignored_token;
        let processed = if in_return_type {
            ignored_token = token.clone().with_ignored_condition();
            context.process_token_ref(&ignored_token)
        } else {
            context.process_token_ref(token)
        };
        if jsx_attribute_end
            && expression_arrow.as_ref().is_some_and(|state| {
                state.arrow_seen && state.depth == 0
            })
        {
            finish_expression_arrow(
                context,
                &mut expression_arrow,
                &mut expression_arrow_stack,
            );
        }
        if finish_after_comma {
            finish_expression_arrow(
                context,
                &mut expression_arrow,
                &mut expression_arrow_stack,
            );
        }
        let actual_line = context.current_line;
        mark_formal_end(&mut formal_ends, context, index);

        if pending_function
            .as_ref()
            .is_some_and(|declaration| declaration.open == index)
        {
            let declaration = pending_function.take().expect("pending JavaScript function");
            if declaration.bodyless_end.is_some() {
                pending_bodyless = Some(declaration);
            } else {
                // Declaration keywords and names remain in global metrics.
                context.current_line = declaration.start_line;
                context.start_function_unqualified(&declaration.name);
                if declaration.optimistic_owner {
                    context.current_function.defined_in_function = true;
                }
                context.current_line = actual_line;
                track_formal_end(
                    &mut formal_ends,
                    &context,
                    &declaration.name,
                    declaration.start_line,
                    declaration.parameters_end,
                );
                apply_parameters(context, declaration.parameters);
                awaiting_body = Some(declaration.body_open);
            }
        } else if pending_arrow
            .as_ref()
            .is_some_and(|declaration| {
                declaration.open == index && declaration.name != "(anonymous)"
            })
        {
            let declaration = pending_arrow.take().expect("pending JavaScript arrow");
            let branch = declaration.branch;
            context.current_line = declaration.start_line;
            context.start_function_unqualified(&declaration.name);
            context.current_line = actual_line;
            track_formal_end(
                &mut formal_ends,
                &context,
                &declaration.name,
                declaration.start_line,
                declaration.parameters_end,
            );
            apply_parameters(context, declaration.parameters);
            match declaration.body {
                ArrowBody::Block(body_open) => awaiting_body = Some(body_open),
                ArrowBody::Expression => {
                    start_expression_arrow(
                        &mut expression_arrow,
                        &mut expression_arrow_stack,
                        ExpressionArrow {
                            depth: 0,
                            braces: 0,
                            angles: 0,
                            block_body: expression_arrow_block_body(&tokens, declaration.arrow),
                            arrow_seen: false,
                            runtime_arrow: declaration.arrow,
                            anonymous: false,
                            branch,
                            ternary_depth: usize::from(branch),
                            start: index,
                        },
                    );
                }
            }
        } else if pending_arrow
            .as_ref()
            .is_some_and(|declaration| {
                declaration.open == index
                    && declaration.name == "(anonymous)"
                    && declaration.property
                    && declaration.parameters.legacy.is_none()
            })
        {
            let declaration = pending_arrow.take().expect("pending quoted property arrow");
            let branch = declaration.branch;
            context.current_line = declaration.start_line;
            context.start_function_unqualified(&declaration.name);
            context.current_line = actual_line;
            track_formal_end(
                &mut formal_ends,
                &context,
                &declaration.name,
                declaration.start_line,
                declaration.parameters_end,
            );
            apply_parameters(context, declaration.parameters);
            match declaration.body {
                ArrowBody::Block(body_open) => awaiting_body = Some(body_open),
                ArrowBody::Expression => {
                    start_expression_arrow(
                        &mut expression_arrow,
                        &mut expression_arrow_stack,
                        ExpressionArrow {
                            depth: 0,
                            braces: 0,
                            angles: 0,
                            block_body: expression_arrow_block_body(&tokens, declaration.arrow),
                            arrow_seen: false,
                            runtime_arrow: declaration.arrow,
                            anonymous: true,
                            branch,
                            ternary_depth: usize::from(branch),
                            start: index,
                        },
                    );
                }
            }
        } else if pending_arrow
            .as_ref()
            .is_some_and(|declaration| {
                declaration.name == "(anonymous)" && declaration.arrow == index
            })
        {
            let declaration = pending_arrow.take().expect("pending anonymous arrow");
            let branch = declaration.branch;
            if declaration.parameters.legacy.is_none() {
                context.add_condition(-declaration.parameters.conditions);
            }
            match declaration.body {
                ArrowBody::Block(body_open) => {
                    awaiting_body = Some(body_open);
                    pending_anonymous_block = Some(declaration);
                }
                ArrowBody::Expression => {
                    if jsx_expression_arrow(&tokens, declaration.open)
                        || return_expression_arrow(&tokens, declaration.open)
                    {
                        pending_anonymous_expression = Some(declaration);
                    } else {
                        context.current_line = declaration.start_line;
                        context.start_function_unqualified(&declaration.name);
                        context.current_line = actual_line;
                        apply_anonymous_parameters(
                            context,
                            declaration.parameters,
                            declaration.property,
                        );
                        start_expression_arrow(
                            &mut expression_arrow,
                            &mut expression_arrow_stack,
                            ExpressionArrow {
                                depth: 0,
                                braces: 0,
                                angles: 0,
                                block_body: expression_arrow_block_body(&tokens, index),
                                arrow_seen: true,
                                runtime_arrow: index,
                                anonymous: true,
                                branch,
                                ternary_depth: usize::from(branch),
                                start: index,
                            },
                        );
                    }
                }
            }
        } else if pending_single
            .as_ref()
            .is_some_and(|declaration| declaration.body_start == index)
        {
            let declaration = pending_single.take().expect("pending single-parameter arrow");
            context.current_line = declaration.start_line;
            context.start_function_unqualified(&declaration.name);
            context.current_line = actual_line;
            context.current_function.full_parameters.push(declaration.parameter);
            start_expression_arrow(
                &mut expression_arrow,
                &mut expression_arrow_stack,
                ExpressionArrow {
                    depth: 0,
                    braces: 0,
                    angles: 0,
                    block_body: block_arrow_body(&tokens, index),
                    arrow_seen: true,
                    runtime_arrow: index,
                    anonymous: declaration.name == "(anonymous)",
                    branch: declaration.branch,
                    ternary_depth: usize::from(declaration.branch),
                    start: index,
                },
            );
        }

        let mut finish_expression = false;
        let mut closes_nested_brace = false;
        let mut closes_jsx_child = false;
        if let Some(state) = expression_arrow.as_mut() {
            if processed
                .as_ref()
                .is_some_and(|token| token.interpolation_delimiter)
            {
                continue;
            }
            if !state.arrow_seen
                && index == state.runtime_arrow
                && processed
                    .as_ref()
                    .is_some_and(|token| token.text == "=>")
            {
                state.arrow_seen = true;
            }
            if state.arrow_seen {
                if let Some(token) = processed.as_ref() {
                    if state.branch && state.depth == 0 {
                        if token.text == "?" && !token.optional && !token.member_name {
                            state.ternary_depth += 1;
                        } else if token.text == ":"
                            && state.ternary_depth > 1
                            && is_ternary_colon(&tokens, index)
                        {
                            state.ternary_depth -= 1;
                        }
                    }
                    match token.text.as_str() {
                        "{" if token.kind == TokenKind::JsxChildBrace => state.depth += 1,
                        "}" if token.kind == TokenKind::JsxChildBraceClose => {
                            closes_jsx_child = state.depth > 0;
                            state.depth = state.depth.saturating_sub(1);
                        }
                        "(" | "[" => state.depth += 1,
                        "{" => {
                            state.depth += 1;
                            state.braces += 1;
                        }
                        "<" if is_type_argument_open(&tokens, index) => state.angles += 1,
                        ">" if state.angles > 0 => state.angles -= 1,
                        ")" | "]" => state.depth = state.depth.saturating_sub(1),
                        "}" => {
                            state.depth = state.depth.saturating_sub(1);
                            if state.braces > 0 {
                                state.braces -= 1;
                                closes_nested_brace = true;
                            }
                        }
                        _ => {}
                    }
                    if state.depth == 0
                        && state.angles == 0
                        && !closes_jsx_child
                        && (!closes_nested_brace
                            || (state.block_body && state.braces == 0 && state.depth == 0))
                        && !followed_by_jsx_attribute_end
                        && ((state.anonymous && matches!(token.text.as_str(), ")" | "]"))
                            || token.text == "}")
                    {
                        finish_expression = true;
                    }
                }
            }
        }
        if finish_expression {
            finish_expression_arrow(
                context,
                &mut expression_arrow,
                &mut expression_arrow_stack,
            );
        }

        if let Some(processed) = processed {
            if processed.interpolation_delimiter {
                continue;
            }
            if processed.kind == TokenKind::JsxChildBrace {
                brace_dispositions.push(true);
                continue;
            }
            if processed.kind == TokenKind::JsxChildBraceClose {
                brace_dispositions.pop();
                continue;
            }
            match processed.text.as_str() {
                "{" => {
                    let function_body = awaiting_body == Some(index);
                    if function_body {
                        awaiting_body = None;
                        if let Some(declaration) = pending_anonymous_block.take() {
                            context.current_line = declaration.start_line;
                            context.start_function_unqualified(&declaration.name);
                            context.current_line = actual_line;
                            apply_anonymous_parameters(
                                context,
                                declaration.parameters,
                                declaration.property,
                            );
                        }
                    }
                    let ignored = !function_body && is_js_ignored_scope(&tokens, index);
                    if !function_body && !ignored {
                        context.add_bare_nesting();
                    }
                    brace_dispositions.push(ignored);
                }
                "}" => {
                    if brace_dispositions.pop() != Some(true) {
                        context.pop_nesting();
                    }
                }
                ";" => {
                    pending_function = None;
                    if expression_arrow.as_ref().is_some_and(|state| {
                        state.arrow_seen && state.depth == 0
                    }) {
                        finish_expression_arrow(
                            context,
                            &mut expression_arrow,
                            &mut expression_arrow_stack,
                        );
                    }
                }
                _ => {}
            }
        }
    }
    if pending_bodyless.is_some() {
        context.abandon_declaration();
    }
    if let Some(state) = expression_arrow.as_ref() {
        let incomplete_group = open_group_depth(&tokens, state.start) > 0 || state.depth > 0;
        if incomplete_group && context.current_function.token_count > 1 {
            let discard_arrow = tokens
                .iter()
                .rev()
                .find(|token| is_code(token))
                .is_some_and(|token| !can_end_expression(token));
            context.current_function.token_count -= 1;
            if discard_arrow {
                context.forgive = true;
            }
            finish_expression_arrow(
                context,
                &mut expression_arrow,
                &mut expression_arrow_stack,
            );
            context.current_function.token_count += 1;
        } else {
            finish_expression_arrow(
                context,
                &mut expression_arrow,
                &mut expression_arrow_stack,
            );
        }
    }
    if expression_arrow.is_none() {
        finish_incomplete_function(context, &tokens, function_keyword_line);
    }
    Ok(())
}

fn finish_incomplete_function(
    context: &mut AnalysisContext,
    tokens: &[Token],
    start_line: i64,
) {
    let Some((_keyword, open, name)) = incomplete_function_declaration(tokens) else {
        return;
    };
    let end_line = context.current_line;
    context.current_line = start_line;
    context.start_function_unqualified(&name);
    context.current_line = end_line;
    let parameters = javascript_parameter_tokens(&tokens[open + 1..]);
    apply_incomplete_parameters(context, parameters);
    let parameter_tokens = tokens[open + 1..]
        .iter()
        .filter(|token| is_code(token) && !token.text.trim().is_empty())
        .count();
    context.set_declaration_token_count(parameter_tokens + 1);
    context.current_function.end_line = end_line;
    context.end_of_function();
    context.current_function.token_count = (context.current_function.token_count
        - parameter_tokens as i64)
        .max(0);
}

fn incomplete_function_declaration(tokens: &[Token]) -> Option<(usize, usize, String)> {
    for keyword in (0..tokens.len()).rev() {
        if !is_code(&tokens[keyword]) || tokens[keyword].text != "function" {
            continue;
        }
        let name = next_code(tokens, keyword + 1)?;
        if !is_code(&tokens[name]) || !is_identifier(&tokens[name].text) {
            continue;
        }
        let open = next_code(tokens, name + 1)?;
        if tokens[open].text != "(" || matching_delimiter(tokens, open, "(", ")").is_some() {
            continue;
        }
        return Some((keyword, open, tokens[name].text.clone()));
    }
    None
}

fn apply_incomplete_parameters(context: &mut AnalysisContext, parameters: ParameterList) {
    context.add_to_long_name(" (");
    if let Some(legacy) = parameters.legacy {
        for parameter in legacy {
            context.parameter(&parameter, None);
        }
    } else {
        for token in parameters.display {
            context.add_to_long_name(&format!(" {token}"));
        }
        context.current_function.full_parameters = parameters.full;
        context.add_condition(parameters.defaults);
    }
}

fn is_assertion_type_end(tokens: &[Token], close: usize) -> bool {
    if tokens[close].text == "." {
        return false;
    }
    let mut parentheses = 0_usize;
    let mut brackets = 0_usize;
    let mut braces = 0_usize;
    let mut angles = 0_usize;
    let mut assertion = None;
    for index in (0..=close).rev() {
        if !is_code(&tokens[index]) {
            continue;
        }
        let text = tokens[index].text.as_str();
        let at_root = parentheses == 0 && brackets == 0 && braces == 0 && angles == 0;
        if at_root && matches!(text, "as" | "satisfies") {
            assertion = Some(index);
            break;
        }
        if at_root && matches!(text, ";" | "=" | "=>" | "," | "?" | ":") {
            return false;
        }
        match text {
            ")" => parentheses += 1,
            "(" => parentheses = parentheses.saturating_sub(1),
            "]" => brackets += 1,
            "[" => brackets = brackets.saturating_sub(1),
            "}" => braces += 1,
            "{" => braces = braces.saturating_sub(1),
            ">" => angles += 1,
            "<" => angles = angles.saturating_sub(1),
            _ => {}
        }
    }
    let Some(assertion) = assertion else {
        return false;
    };
    let mut cursor = assertion + 1;
    let mut saw_type = false;
    let mut expect_type = true;
    let mut parentheses = 0_usize;
    let mut brackets = 0_usize;
    let mut braces = 0_usize;
    let mut angles = 0_usize;
    while cursor <= close {
        if !is_code(&tokens[cursor]) {
            cursor += 1;
            continue;
        }
        let text = tokens[cursor].text.as_str();
        let at_root = parentheses == 0 && brackets == 0 && braces == 0 && angles == 0;
        if at_root && cursor < close
            && matches!(text, ";" | "=" | "=>" | "," | "?" | ":" | "<<" | ">>")
        {
            return false;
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
        saw_type |= !matches!(text, "(" | ")" | "[" | "]" | "{" | "}" | "<" | ">" | "," | "|" | "&" | ".");
        expect_type = matches!(text, "|" | "&" | "keyof" | "readonly" | "typeof" | "extends" | "as");
        cursor += 1;
    }
    saw_type && !expect_type && parentheses == 0 && brackets == 0 && braces == 0 && angles == 0
}

fn can_end_expression(token: &Token) -> bool {
    let text = token.text.as_str();
    let Some(first) = text.chars().next() else {
        return false;
    };
    if first.is_alphanumeric() || matches!(first, '_' | '$' | '#' | '\'' | '"' | '`') {
        return !matches!(
            text,
            "in" | "instanceof" | "typeof" | "new" | "await" | "void" | "delete"
                | "yield" | "of" | "as" | "satisfies" | "keyof" | "extends"
        );
    }
    matches!(text, ")" | "]" | "}" | "++" | "--")
        || (first == '/' && text.len() > 2)
        || (first == '<'
            && text.ends_with('>')
            && (text.contains("</") || text.ends_with("/>")))
}

fn starts_statement(token: &Token) -> bool {
    let text = token.text.as_str();
    let Some(first) = text.chars().next() else {
        return false;
    };
    if first.is_alphanumeric() || matches!(first, '_' | '$' | '#' | '\'' | '"') {
        return !matches!(text, "in" | "instanceof");
    }
    matches!(text, "++" | "--" | "!" | "~" | "{" | "@" | "}" | ")" | "]")
}

fn followed_by_type_argument_close(tokens: &[Token], index: usize) -> bool {
    let Some(close) = next_code(tokens, index + 1) else {
        return false;
    };
    if tokens[close].text != ">" {
        return false;
    }
    matching_type_argument_open(tokens, close)
        .is_some_and(|open| is_type_argument_open(tokens, open))
}

fn type_argument_close_before_call(tokens: &[Token], close: usize) -> bool {
    let Some(next) = next_code(tokens, close + 1) else {
        return false;
    };
    tokens[next].text == "("
        && !tokens[close + 1..next]
            .iter()
            .any(|token| token.newline_count() > 0)
}

fn multiline_type_argument_close(tokens: &[Token], close: usize) -> bool {
    if tokens[close].text != ">" {
        return false;
    }
    let Some(open) = matching_type_argument_open(tokens, close) else {
        return false;
    };
    tokens[open..=close]
        .iter()
        .any(|token| token.newline_count() > 0)
}

fn is_type_argument_end(tokens: &[Token], close: usize) -> bool {
    if is_packed_type_argument(&tokens[close]) {
        return followed_by_new_statement(tokens, close, true);
    }
    if tokens[close].text != ">" {
        return false;
    }
    let Some(open) = matching_type_argument_open(tokens, close) else {
        return false;
    };
    let Some(previous) = previous_code(tokens, open) else {
        return false;
    };
    if !can_take_type_arguments(&tokens[previous].text) {
        return false;
    }
    let (simple, complete) = type_argument_simplicity(tokens, open, close);
    complete && followed_by_new_statement(tokens, close, simple)
}

fn matching_type_argument_open(tokens: &[Token], close: usize) -> Option<usize> {
    let mut depth = 1_usize;
    for index in (0..close).rev() {
        if !is_code(&tokens[index]) {
            continue;
        }
        match tokens[index].text.as_str() {
            ">" => depth += 1,
            "<" => {
                depth -= 1;
                if depth == 0 {
                    return Some(index);
                }
            }
            ";" if depth == 1 => return None,
            _ => {}
        }
    }
    None
}

fn can_take_type_arguments(text: &str) -> bool {
    if matches!(text, ")" | "]" | "!") {
        return true;
    }
    let Some(first) = text.chars().next() else {
        return false;
    };
    (first.is_alphabetic() || matches!(first, '_' | '$' | '#'))
        && !matches!(
            text,
            "in" | "instanceof" | "typeof" | "new" | "await" | "void" | "delete"
                | "yield" | "of" | "as" | "satisfies" | "keyof" | "return" | "throw"
                | "case" | "default" | "else" | "do" | "function" | "const" | "let"
                | "var" | "export" | "async" | "extends"
        )
}

fn type_argument_simplicity(tokens: &[Token], open: usize, close: usize) -> (bool, bool) {
    let mut simple = true;
    let mut complete = false;
    let mut previous = "<";
    for token in &tokens[open + 1..close] {
        if !is_code(token) || token.text.trim().is_empty() {
            continue;
        }
        let text = token.text.as_str();
        if matches!(
            text,
            "+" | "*" | "/" | "%" | "**" | "&&" | "||" | "??" | "++" | "--"
                | "!" | "==" | "!=" | "===" | "!==" | "<=" | ">=" | "<<=" | ">>=" | "^"
        ) {
            return (false, false);
        }
        complete = true;
        if simple {
            simple = simple_type_token(previous, text);
        }
        previous = text;
    }
    (simple, complete)
}

fn simple_type_token(previous: &str, token: &str) -> bool {
    if token == "super" {
        return false;
    }
    if previous == "[" {
        return token == "]";
    }
    if matches!(token, "<" | ">" | "," | "|" | "&" | "[") {
        return true;
    }
    if token == "." {
        return is_identifier(previous)
            && !matches!(
                previous,
                "any" | "unknown" | "never" | "number" | "bigint" | "boolean" | "string"
                    | "symbol" | "object" | "void" | "undefined" | "null" | "this" | "true"
                    | "false"
            );
    }
    let Some(first) = token.chars().next() else {
        return false;
    };
    if first == '<' && token.len() > 2 && token.ends_with('>') {
        return true;
    }
    if previous == "typeof" {
        return !matches!(
            token,
            "in" | "instanceof" | "typeof" | "new" | "await" | "void" | "delete"
                | "yield" | "of" | "as" | "satisfies" | "keyof" | "return" | "throw"
                | "case" | "default" | "else" | "do" | "function" | "const" | "let"
                | "var" | "export" | "async" | "extends"
        ) && is_identifier(token);
    }
    if previous == "-" && first.is_ascii_digit() {
        return true;
    }
    if matches!(previous, "<" | "," | "." | "|" | "&" | "keyof" | "readonly") {
        return matches!(first, '\'' | '"' | '-')
            || first.is_ascii_digit()
            || (first == '`' && !token.contains("${"))
            || is_identifier(token);
    }
    false
}

fn followed_by_new_statement(tokens: &[Token], close: usize, simple: bool) -> bool {
    let mut newline = false;
    for token in &tokens[close + 1..] {
        if token.is_whitespace() || token.is_newline() || token.is_comment() {
            newline |= token.is_newline() || token.newline_count() > 0;
            continue;
        }
        if !newline {
            return false;
        }
        if simple {
            return starts_statement(token);
        }
        return matches!(
            token.text.as_str(),
            "if" | "else" | "for" | "while" | "do" | "switch" | "case" | "default"
                | "try" | "catch" | "finally" | "break" | "continue" | "return" | "throw"
                | "debugger" | "const" | "var" | "export" | ")" | "]" | "}"
        );
    }
    false
}

fn open_group_depth(tokens: &[Token], end: usize) -> usize {
    let mut groups = Vec::new();
    for token in &tokens[..end] {
        if !is_code(token) {
            continue;
        }
        match token.text.as_str() {
            "(" | "[" => groups.push(token.text.as_str()),
            ")" if groups.last() == Some(&"(") => {
                groups.pop();
            }
            "]" if groups.last() == Some(&"[") => {
                groups.pop();
            }
            _ => {}
        }
    }
    groups.len()
}

fn track_formal_end(
    formal_ends: &mut Vec<FormalEnd>,
    context: &AnalysisContext,
    name: &str,
    start_line: i64,
    close: usize,
) {
    formal_ends.push(FormalEnd {
        close,
        name: name.to_owned(),
        start_line,
        depth: context.stacked_functions.len(),
    });
}

fn mark_formal_end(
    formal_ends: &mut Vec<FormalEnd>,
    context: &mut AnalysisContext,
    index: usize,
) {
    let depth = context.stacked_functions.len();
    let current_name = context.current_function.name.as_str();
    let current_line = context.current_function.start_line;
    formal_ends.retain(|end| {
        end.depth < depth
            || (end.depth == depth
                && end.name.as_str() == current_name
                && end.start_line == current_line)
    });
    let Some(position) = formal_ends.iter().position(|end| {
        end.close == index
            && end.depth == depth
            && end.name.as_str() == current_name
            && end.start_line == current_line
    }) else {
        return;
    };
    context.mark_formal_end();
    formal_ends.remove(position);
}

fn expression_arrow_block_body(tokens: &[Token], arrow: usize) -> bool {
    let Some(body) = next_code(tokens, arrow + 1) else {
        return false;
    };
    block_arrow_body(tokens, body)
}

fn block_arrow_body(tokens: &[Token], body: usize) -> bool {
    if tokens[body].text == "{" {
        return true;
    }
    let Some(arrow) = next_code(tokens, body + 1) else {
        return false;
    };
    if tokens[arrow].text != "=>" {
        return false;
    }
    next_code(tokens, arrow + 1)
        .is_some_and(|next| tokens[next].text == "{")
}

fn jsx_expression_arrow(tokens: &[Token], open: usize) -> bool {
    let previous = generic_arrow_prefix(tokens, open).unwrap_or_else(|| previous_code(tokens, open));
    let previous = unwrap_async_prefix(tokens, previous);
    previous.is_some_and(|previous| {
        tokens[previous].kind == TokenKind::JsxMarkup
            && tokens[previous].text.ends_with('{')
    })
}

fn return_expression_arrow(tokens: &[Token], open: usize) -> bool {
    let previous = generic_arrow_prefix(tokens, open).unwrap_or_else(|| previous_code(tokens, open));
    let previous = unwrap_async_prefix(tokens, previous);
    if !previous.is_some_and(|previous| tokens[previous].text == "return") {
        return false;
    }
    let Some(close) = matching_delimiter(tokens, open, "(", ")") else {
        return false;
    };
    let Some(arrow) = arrow_after_parameters(tokens, close) else {
        return false;
    };
    let Some(body) = next_code(tokens, arrow + 1) else {
        return false;
    };
    tokens[body].text != "["
}

fn start_anonymous_expression_arrow(
    declaration: PendingArrow,
    tokens: &[Token],
    context: &mut AnalysisContext,
    current: &mut Option<ExpressionArrow>,
    stack: &mut Vec<ExpressionArrow>,
) {
    let body_start = next_code(tokens, declaration.arrow + 1)
        .expect("anonymous expression arrow body");
    let depth = anonymous_expression_depth(tokens, declaration.open, body_start);
    let actual_line = context.current_line;
    context.current_line = declaration.start_line;
    context.start_function_unqualified(&declaration.name);
    context.current_line = actual_line;
    apply_anonymous_parameters(context, declaration.parameters, declaration.property);
    start_expression_arrow(
        current,
        stack,
        ExpressionArrow {
            depth,
            braces: 0,
            angles: 0,
            block_body: expression_arrow_block_body(tokens, declaration.arrow),
            arrow_seen: true,
            runtime_arrow: declaration.arrow,
            anonymous: true,
            branch: declaration.branch,
            ternary_depth: usize::from(declaration.branch),
            start: declaration.open,
        },
    );
}

fn anonymous_expression_depth(tokens: &[Token], open: usize, body_start: usize) -> usize {
    let start = (0..open)
        .rev()
        .find(|&index| {
            (tokens[index].kind == TokenKind::JsxMarkup
                && tokens[index].text.ends_with('{'))
                || tokens[index].kind == TokenKind::JsxChildBrace
        })
        .map_or(0, |index| index + 1);
    let mut depth = open_group_depth(&tokens[start..open], open - start);
    if matches!(tokens[body_start].text.as_str(), "(" | "[") {
        depth += 1;
    }
    depth
}

fn start_expression_arrow(
    current: &mut Option<ExpressionArrow>,
    stack: &mut Vec<ExpressionArrow>,
    state: ExpressionArrow,
) {
    if let Some(previous) = current.take() {
        stack.push(previous);
    }
    *current = Some(state);
}

fn finish_expression_arrow(
    context: &mut AnalysisContext,
    current: &mut Option<ExpressionArrow>,
    stack: &mut Vec<ExpressionArrow>,
) {
    let finished_block = current.as_ref().is_some_and(|state| state.block_body);
    context.pop_nesting();
    *current = stack.pop();
    if finished_block
        && current.as_ref().is_some_and(|state| {
            state.block_body && state.arrow_seen && state.depth == 0 && state.angles == 0
        })
    {
        finish_expression_arrow(context, current, stack);
    }
}

fn keyword_method_name_indices(tokens: &[Token]) -> BTreeSet<usize> {
    let mut indices = BTreeSet::new();
    for open in 0..tokens.len() {
        if tokens[open].text != "(" || !is_code(&tokens[open]) {
            continue;
        }
        let Some(name) = previous_code(tokens, open) else {
            continue;
        };
        if !is_method_control_keyword(&tokens[name].text) {
            continue;
        }
        let Some(close) = matching_delimiter(tokens, open, "(", ")") else {
            continue;
        };
        if arrow_after_parameters(tokens, close).is_some() {
            continue;
        }
        let Some(body) = javascript_function_body_open(tokens, close) else {
            continue;
        };
        if is_keyword_method_scope(tokens, body) {
            indices.insert(name);
        }
    }
    indices
}

fn declaration_return_type_condition_range(tokens: &[Token], colon: usize) -> Option<(usize, usize)> {
    if tokens[colon].text != ":"
        || previous_code(tokens, colon).is_none_or(|previous| tokens[previous].text != ")")
        || (is_ternary_colon(tokens, colon) && !is_declaration_return_colon(tokens, colon))
    {
        return None;
    }
    let close = previous_code(tokens, colon)?;
    let body = javascript_function_body_open(tokens, close)?;
    if !(colon + 1..body).any(|index| is_code(&tokens[index]) && tokens[index].text == "?") {
        return None;
    }
    let end = previous_code(tokens, body)?;
    (end > colon).then_some((colon + 1, end))
}

fn is_declaration_return_colon(tokens: &[Token], colon: usize) -> bool {
    let Some(close) = previous_code(tokens, colon) else {
        return false;
    };
    if tokens[close].text != ")" {
        return false;
    }
    let mut depth = 0_usize;
    let mut open = None;
    for index in (0..=close).rev() {
        if !is_code(&tokens[index]) {
            continue;
        }
        match tokens[index].text.as_str() {
            ")" => depth += 1,
            "(" => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    open = Some(index);
                    break;
                }
            }
            _ => {}
        }
    }
    let Some(open) = open else {
        return false;
    };
    let Some(mut name) = previous_code(tokens, open) else {
        return false;
    };
    if tokens[name].text == ">" {
        let Some(type_open) = matching_type_argument_open(tokens, name) else {
            return false;
        };
        let Some(before_type) = previous_code(tokens, type_open) else {
            return false;
        };
        name = before_type;
    }
    let before_name = if tokens[name].text == "]" {
        let Some(computed_open) = computed_method_open(tokens, name) else {
            return false;
        };
        previous_code(tokens, computed_open)
    } else {
        if !is_identifier(&tokens[name].text)
            && !tokens[name].text.starts_with('\\')
            && !tokens[name].text.chars().any(|character| !character.is_ascii())
        {
            return false;
        }
        previous_code(tokens, name)
    };
    before_name.is_none_or(|before| {
        !matches!(
            tokens[before].text.as_str(),
            "?" | ":" | "=" | "return" | "throw" | "=>" | "," | "(" | "[" | "." | "?."
        )
    })
}

fn return_type_condition_range(tokens: &[Token], colon: usize) -> Option<(usize, usize)> {
    if tokens[colon].text != ":"
        || previous_code(tokens, colon).is_none_or(|previous| tokens[previous].text != ")")
        || is_ternary_colon(tokens, colon)
    {
        return None;
    }
    let close = previous_code(tokens, colon)?;
    let arrow = arrow_after_parameters(tokens, close)?;
    let end = previous_code(tokens, arrow)?;
    (end > colon).then_some((colon + 1, end))
}

fn record_parameter_type_annotations(
    tokens: &[Token],
    open: usize,
    close: usize,
    indices: &mut BTreeSet<usize>,
) {
    let mut depth = 0_usize;
    let mut initializing = false;
    for index in open + 1..close {
        if !is_code(&tokens[index]) {
            continue;
        }
        let text = tokens[index].text.as_str();
        if depth == 0 && text == "=" {
            initializing = true;
            continue;
        }
        if depth == 0 && text == "," {
            initializing = false;
            continue;
        }
        if depth == 0 && text == ":" && !initializing {
            if let Some(end) = parameter_type_end(tokens, index, close) {
                if end > index {
                    indices.extend(index + 1..=end);
                }
            }
            continue;
        }
        match text {
            "(" | "[" | "{" | "<" | "${" => depth += 1,
            ")" | "]" | "}" | ">" => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
}

fn parameter_type_end(tokens: &[Token], colon: usize, close: usize) -> Option<usize> {
    let mut depth = 0_usize;
    for index in colon + 1..close {
        if !is_code(&tokens[index]) {
            continue;
        }
        let text = tokens[index].text.as_str();
        if depth == 0 && matches!(text, "," | "=") {
            return previous_code(tokens, index);
        }
        match text {
            "(" | "[" | "{" | "<" | "${" => depth += 1,
            ")" | "]" | "}" | ">" => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    previous_code(tokens, close)
}

fn type_only_region(tokens: &[Token], index: usize) -> Option<usize> {
    match tokens[index].text.as_str() {
        "interface" => {
            let name = next_code(tokens, index + 1)?;
            if !is_code(&tokens[name]) || !is_identifier(&tokens[name].text) {
                return None;
            }
            let open = (name + 1..tokens.len()).find(|index| {
                is_code(&tokens[*index]) && tokens[*index].text == "{"
            })?;
            matching_delimiter(tokens, open, "{", "}")
        }
        "type" => {
            let name = next_code(tokens, index + 1)?;
            if !is_code(&tokens[name]) || !is_identifier(&tokens[name].text) {
                return None;
            }
            let mut cursor = next_code(tokens, name + 1)?;
            if tokens[cursor].text == "<" {
                cursor = matching_delimiter(tokens, cursor, "<", ">")?;
                cursor = next_code(tokens, cursor + 1)?;
            }
            if tokens[cursor].text != "=" {
                return None;
            }
            let body = next_code(tokens, cursor + 1)?;
            if tokens[body].text == "{" {
                matching_delimiter(tokens, body, "{", "}")
            } else {
                type_line_end(tokens, cursor)
            }
        }
        "declare" => {
            let function = next_code(tokens, index + 1)?;
            if tokens[function].text != "function" {
                return None;
            }
            type_line_end(tokens, function)
        }
        "abstract" => {
            if previous_code(tokens, index)
                .is_some_and(|previous| tokens[previous].text == ":")
            {
                return None;
            }
            let name = next_code(tokens, index + 1)?;
            if !is_code(&tokens[name]) || !is_identifier(&tokens[name].text) {
                return None;
            }
            let open = next_code(tokens, name + 1)?;
            if tokens[open].text != "(" {
                return None;
            }
            type_line_end(tokens, open)
        }
        "{" if is_type_literal(tokens, index) => {
            matching_delimiter(tokens, index, "{", "}")
        }
        ":" if is_class_field_annotation(tokens, index) => type_line_end(tokens, index),
        _ => None,
    }
}

fn is_class_field_annotation(tokens: &[Token], colon: usize) -> bool {
    let Some(previous) = previous_code(tokens, colon) else {
        return false;
    };
    if tokens[previous].text == ")" {
        return false;
    }
    let mut braces = 0_usize;
    let mut parentheses = 0_usize;
    let mut brackets = 0_usize;
    for index in (0..colon).rev() {
        if !is_code(&tokens[index]) {
            continue;
        }
        match tokens[index].text.as_str() {
            "}" => braces += 1,
            "{" => {
                if braces == 0 {
                    return parentheses == 0 && brackets == 0 && is_class_header(tokens, index);
                }
                braces -= 1;
            }
            ")" => parentheses += 1,
            "(" => {
                if parentheses == 0 && braces == 0 {
                    return false;
                }
                parentheses = parentheses.saturating_sub(1);
            }
            "]" => brackets += 1,
            "[" => {
                if brackets == 0 && braces == 0 {
                    return false;
                }
                brackets = brackets.saturating_sub(1);
            }
            "=" | ";" if braces == 0 && parentheses == 0 && brackets == 0 => return false,
            _ => {}
        }
    }
    false
}

fn is_class_header(tokens: &[Token], open: usize) -> bool {
    let Some(previous) = previous_code(tokens, open) else {
        return false;
    };
    if !is_identifier(&tokens[previous].text)
        && !matches!(tokens[previous].text.as_str(), ">" | ")" | "]")
    {
        return false;
    }
    let mut cursor = previous;
    for _ in 0..32 {
        if tokens[cursor].text == "class" {
            return true;
        }
        if matches!(
            tokens[cursor].text.as_str(),
            ";" | "{" | "}" | "=" | "return" | "," | ":"
        ) {
            return false;
        }
        let Some(previous) = previous_code(tokens, cursor) else {
            return false;
        };
        cursor = previous;
    }
    false
}

fn is_type_literal(tokens: &[Token], index: usize) -> bool {
    if tokens[index].kind == TokenKind::JsxChildBrace {
        return false;
    }
    if inside_angle_brackets(tokens, index) {
        return true;
    }
    let Some(previous) = previous_code(tokens, index) else {
        return false;
    };
    if tokens[previous].text == "as" {
        if let Some(before) = previous_code(tokens, previous) {
            if tokens[before].text == "asserts" {
                return false;
            }
        }
    }
    matches!(
        tokens[previous].text.as_str(),
        "as" | "satisfies" | "extends" | "implements" | "keyof" | "readonly"
    )
}

fn type_line_end(tokens: &[Token], mut index: usize) -> Option<usize> {
    let mut parentheses = 0_usize;
    let mut brackets = 0_usize;
    let mut braces = 0_usize;
    let mut angles = 0_usize;
    let class_field = tokens[index].text == ":";
    while index < tokens.len() {
        let token = &tokens[index];
        if token.is_newline()
            && parentheses == 0
            && brackets == 0
            && braces == 0
            && angles == 0
        {
            return Some(index);
        }
        if is_code(token) {
            if class_field
                && token.text == "="
                && parentheses == 0
                && brackets == 0
                && braces == 0
                && angles == 0
            {
                return Some(index);
            }
            match token.text.as_str() {
                "(" => parentheses += 1,
                ")" => parentheses = parentheses.saturating_sub(1),
                "[" => brackets += 1,
                "]" => brackets = brackets.saturating_sub(1),
                "{" => braces += 1,
                "}" if braces > 0 => braces -= 1,
                "<" => angles += 1,
                ">" => angles = angles.saturating_sub(1),
                "}" | ";" if parentheses == 0 && brackets == 0 && braces == 0 && angles == 0 => {
                    return Some(index);
                }
                _ => {}
            }
        }
        index += 1;
    }
    None
}

fn anonymous_arrow_declaration(
    tokens: &[Token],
    open: usize,
    start_line: i64,
) -> Option<PendingArrow> {
    let previous = generic_arrow_prefix(tokens, open).unwrap_or_else(|| previous_code(tokens, open));
    let previous = unwrap_async_prefix(tokens, previous);
    if previous.is_some_and(|previous| {
        let jsx_attribute_prefix = tokens[previous].kind == TokenKind::JsxMarkup
            && tokens[previous].text.ends_with('{');
        !jsx_attribute_prefix
            && !matches!(
                tokens[previous].text.as_str(),
                "[" | "(" | "{" | "," | ";" | "return" | "?"
            )
    }) || inside_angle_brackets(tokens, open)
    {
        return None;
    }
    let close = matching_delimiter(tokens, open, "(", ")")?;
    let arrow = arrow_after_parameters(tokens, close)?;
    let body = next_code(tokens, arrow + 1)?;
    if is_type_arrow_body(tokens, body) {
        return None;
    }
    Some(PendingArrow {
        name: "(anonymous)".to_owned(),
        open,
        parameters_end: close,
        arrow,
        body: if tokens[body].text == "{" {
            ArrowBody::Block(body)
        } else {
            ArrowBody::Expression
        },
        parameters: javascript_parameter_tokens(&tokens[open + 1..close]),
        start_line,
        branch: is_branch_arrow(tokens, open),
        property: quoted_property_arrow(tokens, open),
    })
}

fn is_type_arrow_body(tokens: &[Token], body: usize) -> bool {
    if tokens[body].text == "{" {
        return false;
    }
    let Some(next) = next_code(tokens, body + 1) else {
        return false;
    };
    matches!(
        tokens[body].text.as_str(),
        "void" | "boolean" | "string" | "number" | "unknown" | "any" | "object"
            | "Object" | "Array" | "Map" | "Promise"
    ) && matches!(
        tokens[next].text.as_str(),
        ">" | ")" | "]" | "," | ";"
    )
}

fn inside_angle_brackets(tokens: &[Token], open: usize) -> bool {
    let mut depth = 0_usize;
    for index in 0..open {
        if !is_code(&tokens[index]) {
            continue;
        }
        match tokens[index].text.as_str() {
            "<" if depth > 0 => depth += 1,
            "<" if is_type_argument_open(tokens, index) => depth = 1,
            ">" if depth > 0 => depth -= 1,
            _ => {}
        }
    }
    depth > 0
}

fn is_type_argument_open(tokens: &[Token], index: usize) -> bool {
    if tokens[index].text != "<" {
        return false;
    }
    let Some(previous) = previous_code(tokens, index) else {
        return true;
    };
    let text = tokens[previous].text.as_str();
    let expression_prefix = matches!(
        text,
        "=" | "(" | "[" | "," | "?" | ":" | "return" | "throw" | "yield" | "await"
            | "async" | "=>" | "default"
    );
    if tokens[index].space_before && !expression_prefix {
        return false;
    }
    can_take_type_arguments(text) || expression_prefix
}

fn computed_method_open(tokens: &[Token], close: usize) -> Option<usize> {
    if tokens[close].text != "]" {
        return None;
    }
    let mut depth = 1_usize;
    for index in (0..close).rev() {
        if !is_code(&tokens[index]) {
            continue;
        }
        match tokens[index].text.as_str() {
            "]" => depth += 1,
            "[" => {
                depth -= 1;
                if depth == 0 {
                    let before = previous_code(tokens, index)?;
                    let newline_before = (before + 1..index)
                        .any(|index| tokens[index].kind == TokenKind::Newline);
                    return (matches!(tokens[before].text.as_str(), "{" | "," | ";")
                        || newline_before)
                    .then_some(index);
                }
            }
            "{" | ";" if depth == 1 => return None,
            _ => {}
        }
    }
    None
}

fn javascript_method_declaration(
    tokens: &[Token],
    open: usize,
    start_line: i64,
) -> Option<PendingFunction> {
    let name_index = previous_code(tokens, open)?;
    let computed_open = computed_method_open(tokens, name_index);
    let computed = computed_open.is_some();
    if !computed && (!is_code(&tokens[name_index]) || !is_identifier(&tokens[name_index].text)) {
        return None;
    }
    let member_call = previous_code(tokens, name_index)
        .is_some_and(|previous| matches!(tokens[previous].text.as_str(), "." | "?."));
    let constructor_call = previous_code(tokens, name_index).is_some_and(|previous| {
        tokens[previous].text == "new"
            && previous_code(tokens, previous).is_none_or(|before| {
                !matches!(tokens[before].text.as_str(), "." | "?.")
            })
    });
    if member_call || constructor_call {
        return None;
    }
    let close = matching_delimiter(tokens, open, "(", ")")?;
    if arrow_after_parameters(tokens, close).is_some() {
        return None;
    }
    let bodyless_end = (method_declaration_scope(tokens, open)
        && method_signature_follower(tokens, close))
    .then(|| bodyless_signature_end(tokens, close))
    .flatten();
    let body_open = bodyless_end
        .or_else(|| javascript_function_body_open(tokens, close))?;
    if is_method_control_keyword(&tokens[name_index].text)
        && !is_keyword_method_scope(tokens, body_open)
    {
        return None;
    }
    let name = if let Some(computed_open) = computed_open {
        computed_method_name(tokens, computed_open, name_index)
    } else {
        previous_code(tokens, name_index)
            .filter(|previous| matches!(tokens[*previous].text.as_str(), "get" | "set"))
            .map(|previous| format!("{} {}", tokens[previous].text, tokens[name_index].text))
            .unwrap_or_else(|| tokens[name_index].text.clone())
    };
    let optimistic_owner = has_optimistic_object_owner(tokens, body_open);
    Some(PendingFunction {
        name,
        open,
        parameters_end: close,
        body_open,
        parameters: javascript_parameter_tokens(&tokens[open + 1..close]),
        start_line,
        optimistic_owner,
        bodyless_end,
    })
}

fn computed_method_name(tokens: &[Token], open: usize, close: usize) -> String {
    let mut name = tokens[open + 1..close]
        .iter()
        .filter(|token| is_code(token))
        .map(|token| token.text.as_str())
        .collect::<String>()
        .replace(['\'', '"', '+', ' '], "");
    let Some(first) = name.chars().next() else {
        return "(anonymous)".to_owned();
    };
    if !first.is_alphabetic() && !matches!(first, '_' | '$' | '#') {
        return "(anonymous)".to_owned();
    }
    name.replace_range(..first.len_utf8(), &first.to_lowercase().to_string());
    name
}

fn method_declaration_scope(tokens: &[Token], open: usize) -> bool {
    let Some(enclosing) = enclosing_brace(tokens, open) else {
        return false;
    };
    is_class_header(tokens, enclosing) || is_object_literal_open(tokens, enclosing)
}

fn method_signature_follower(tokens: &[Token], close: usize) -> bool {
    if next_code(tokens, close + 1).is_none() {
        return true;
    }
    let mut cursor = close + 1;
    while cursor < tokens.len()
        && matches!(tokens[cursor].kind, TokenKind::Whitespace | TokenKind::Comment)
    {
        cursor += 1;
    }
    if cursor < tokens.len() && tokens[cursor].kind == TokenKind::Newline {
        return true;
    }
    next_code(tokens, close + 1).is_some_and(|next| {
        matches!(tokens[next].text.as_str(), "{" | ":" | "is" | ";")
    })
}

fn nested_method_member(tokens: &[Token], open: usize) -> bool {
    let Some(name) = previous_code(tokens, open) else {
        return false;
    };
    let mut cursor = previous_code(tokens, name);
    while cursor.is_some_and(|index| {
        matches!(tokens[index].text.as_str(), "static" | "async" | "get" | "set" | "*")
    }) {
        cursor = previous_code(tokens, cursor.expect("checked above"));
    }
    cursor.is_some_and(|index| {
        matches!(tokens[index].text.as_str(), "{" | "}" | ";" | ",")
    })
}

fn nested_method_body(tokens: &[Token], close: usize, body_open: usize) -> bool {
    let Some(after) = next_code(tokens, close + 1) else {
        return false;
    };
    if !matches!(tokens[after].text.as_str(), "{" | ":" | "is") {
        return false;
    }
    !(after + 1..body_open).any(|index| {
        is_code(&tokens[index]) && matches!(tokens[index].text.as_str(), "," | ";" | "=>")
    })
}

fn nested_method_scope(tokens: &[Token], body_open: usize) -> bool {
    let Some(object_open) = enclosing_brace(tokens, body_open) else {
        return false;
    };
    is_object_literal_open(tokens, object_open) || is_class_header(tokens, object_open)
}

fn has_optimistic_object_owner(tokens: &[Token], body_open: usize) -> bool {
    let Some(object_open) = enclosing_brace(tokens, body_open) else {
        return false;
    };
    if !is_object_literal_open(tokens, object_open) {
        return false;
    }
    let Some(mut open) = previous_code(tokens, object_open) else {
        return false;
    };
    while tokens[open].text == "(" {
        let Some(previous) = previous_code(tokens, open) else {
            return false;
        };
        if tokens[previous].text == "=" {
            return true;
        }
        open = previous;
    }
    false
}

fn is_keyword_method_scope(tokens: &[Token], body_open: usize) -> bool {
    let Some(enclosing) = enclosing_brace(tokens, body_open) else {
        return false;
    };
    is_class_header(tokens, enclosing) || is_object_literal_open(tokens, enclosing)
}

fn enclosing_brace(tokens: &[Token], open: usize) -> Option<usize> {
    let mut depth = 0_usize;
    for index in (0..open).rev() {
        if !is_code(&tokens[index]) {
            continue;
        }
        match tokens[index].text.as_str() {
            "}" => depth += 1,
            "{" if depth == 0 => return Some(index),
            "{" => depth -= 1,
            _ => {}
        }
    }
    None
}

fn is_object_literal_open(tokens: &[Token], open: usize) -> bool {
    let Some(previous) = previous_code(tokens, open) else {
        return false;
    };
    if tokens[previous].text == ":" && is_statement_label_colon(tokens, previous) {
        return false;
    }
    if matches!(tokens[previous].text.as_str(), "return" | "yield")
        && tokens[previous + 1..open]
            .iter()
            .any(|token| token.is_newline() || token.text.contains('\n'))
    {
        return false;
    }
    matches!(
        tokens[previous].text.as_str(),
        "=" | "(" | "[" | "," | ":" | "?" | "return" | "yield"
    ) || is_await_catch_object(tokens, open)
}

fn is_await_catch_object(tokens: &[Token], open: usize) -> bool {
    if previous_code(tokens, open).is_none_or(|previous| tokens[previous].text != "await") {
        return false;
    }
    let mut depth = 0_usize;
    for index in open + 1..tokens.len() {
        if !is_code(&tokens[index]) {
            continue;
        }
        match tokens[index].text.as_str() {
            "{" => depth += 1,
            "}" if depth == 0 => return false,
            "}" => depth -= 1,
            "catch" if depth == 0 => {
                let Some(paren) = next_code(tokens, index + 1) else {
                    return false;
                };
                if tokens[paren].text != "(" {
                    continue;
                }
                let Some(close) = matching_delimiter(tokens, paren, "(", ")") else {
                    return false;
                };
                if next_code(tokens, close + 1)
                    .is_some_and(|next| tokens[next].text == "{")
                {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

fn is_statement_label_colon(tokens: &[Token], colon: usize) -> bool {
    let Some(value) = previous_code(tokens, colon) else {
        return false;
    };
    let mut cursor = value;
    for _ in 0..32 {
        if tokens[cursor].text == "case" {
            return true;
        }
        if matches!(tokens[cursor].text.as_str(), ";" | "{" | "}") {
            break;
        }
        let Some(previous) = previous_code(tokens, cursor) else {
            break;
        };
        cursor = previous;
    }
    let Some(before) = previous_code(tokens, value) else {
        return false;
    };
    if !matches!(tokens[before].text.as_str(), "{" | ";" | "}") {
        return false;
    }
    let Some(enclosing) = enclosing_brace(tokens, colon) else {
        return false;
    };
    !is_object_literal_open(tokens, enclosing) && !is_class_header(tokens, enclosing)
}

fn is_method_control_keyword(token: &str) -> bool {
    matches!(
        token,
        "if" | "for" | "while" | "switch" | "catch" | "with" | "function" | "return"
            | "typeof" | "new" | "delete" | "void" | "await" | "yield" | "else" | "do"
    )
}

fn is_js_ignored_scope(tokens: &[Token], open: usize) -> bool {
    let Some(previous) = previous_code(tokens, open) else {
        return false;
    };
    if matches!(
        tokens[previous].text.as_str(),
        "=" | "(" | "[" | "," | ":" | "?" | "return"
    ) || is_await_catch_object(tokens, open)
    {
        return true;
    }
    let mut cursor = open;
    for _ in 0..32 {
        let Some(previous) = previous_code(tokens, cursor) else {
            return false;
        };
        match tokens[previous].text.as_str() {
            "class" => return true,
            ";" | "{" | "}" => return false,
            _ => cursor = previous,
        }
    }
    false
}

fn record_bodyless_return_type(
    tokens: &[Token],
    declaration: &PendingFunction,
    indices: &mut BTreeSet<usize>,
    conditions: &mut Option<(usize, usize)>,
) {
    let Some(boundary) = declaration.bodyless_end else {
        return;
    };
    let Some(end) = previous_code(tokens, boundary) else {
        return;
    };
    if end <= declaration.parameters_end {
        return;
    }
    indices.extend(declaration.parameters_end + 1..=end);
    *conditions = Some((declaration.parameters_end + 1, end));
}

fn bodyless_signature_end(tokens: &[Token], close: usize) -> Option<usize> {
    let body = javascript_function_body_open(tokens, close);
    let limit = body.unwrap_or(tokens.len());
    let mut cursor = close + 1;
    while cursor < limit {
        if tokens[cursor].kind == TokenKind::Newline {
            let next = next_code(tokens, cursor + 1);
            if next == body {
                cursor += 1;
                continue;
            }
            if next.is_none_or(|next| {
                next >= limit
                    || declaration_header_at(tokens, next)
                    || !type_continuation_at(tokens, cursor)
            }) {
                return Some(cursor);
            }
        }
        if !is_code(&tokens[cursor]) {
            cursor += 1;
            continue;
        }
        match tokens[cursor].text.as_str() {
            ";" | "}" => return Some(cursor),
            "{" if is_return_type_literal(tokens, cursor) => {
                cursor = matching_delimiter(tokens, cursor, "{", "}")? + 1;
                continue;
            }
            "{" => return None,
            "(" | "[" => {
                if declaration_header_at(tokens, cursor) {
                    return Some(cursor);
                }
                let (left, right) = if tokens[cursor].text == "(" {
                    ("(", ")")
                } else {
                    ("[", "]")
                };
                cursor = matching_delimiter(tokens, cursor, left, right)? + 1;
                continue;
            }
            "<" if is_type_argument_open(tokens, cursor) => {
                cursor = matching_delimiter(tokens, cursor, "<", ">")? + 1;
                continue;
            }
            _ => {}
        }
        cursor += 1;
    }
    body.is_none().then_some(tokens.len())
}

fn declaration_header_at(tokens: &[Token], index: usize) -> bool {
    if tokens[index].text == "function" {
        return true;
    }
    if tokens[index].text == "[" {
        let Some(close) = matching_delimiter(tokens, index, "[", "]") else {
            return false;
        };
        let Some(open) = next_code(tokens, close + 1) else {
            return false;
        };
        return tokens[open].text == "(" && declaration_follower(tokens, open);
    }
    if !is_identifier(&tokens[index].text)
        && !tokens[index].text.starts_with('\\')
        && !tokens[index].text.chars().any(|character| !character.is_ascii())
    {
        return false;
    }
    if tokens[index].text == "new"
        && previous_code(tokens, index).is_some_and(|previous| {
            tokens[previous].text == "abstract"
        })
    {
        return false;
    }
    if previous_code(tokens, index).is_some_and(|previous| {
        matches!(
            tokens[previous].text.as_str(),
            "." | "?." | "=" | ":" | "=>" | "," | "?" | "|" | "&" | "return"
        )
    }) {
        return false;
    }
    let Some(open) = next_code(tokens, index + 1) else {
        return false;
    };
    tokens[open].text == "(" && declaration_follower(tokens, open)
}

fn declaration_follower(tokens: &[Token], open: usize) -> bool {
    let Some(close) = matching_delimiter(tokens, open, "(", ")") else {
        return false;
    };
    if next_code(tokens, close + 1).is_none() {
        return true;
    }
    let mut cursor = close + 1;
    while cursor < tokens.len()
        && matches!(tokens[cursor].kind, TokenKind::Whitespace | TokenKind::Comment)
    {
        cursor += 1;
    }
    if cursor < tokens.len() && tokens[cursor].kind == TokenKind::Newline {
        return true;
    }
    next_code(tokens, close + 1).is_some_and(|next| {
        matches!(tokens[next].text.as_str(), "{" | ":" | "is" | ";")
    })
}

fn type_continuation_at(tokens: &[Token], newline: usize) -> bool {
    let Some(previous) = previous_code(tokens, newline) else {
        return false;
    };
    let Some(next) = next_code(tokens, newline + 1) else {
        return false;
    };
    if matches!(
        tokens[next].text.as_str(),
        "extends"
            | "infer"
            | "is"
            | "as"
            | "satisfies"
            | "keyof"
            | "readonly"
            | "unique"
            | "typeof"
            | "|"
            | "&"
            | "?"
            | ":"
            | "=>"
            | "."
            | "<"
            | "["
            | "]"
            | ")"
            | ","
            | "("
    ) {
        return true;
    }
    if matches!(
        tokens[previous].text.as_str(),
        "extends"
            | "infer"
            | "is"
            | "asserts"
            | "typeof"
            | "keyof"
            | "readonly"
            | "unique"
            | "abstract"
            | "new"
            | "|"
            | "&"
            | "?"
            | ":"
            | "=>"
            | "."
            | ","
            | "("
    ) {
        return true;
    }
    tokens[next].text == "{" && is_return_type_literal(tokens, next)
}

fn javascript_function_body_open(tokens: &[Token], close: usize) -> Option<usize> {
    let next = next_code(tokens, close + 1)?;
    if !matches!(tokens[next].text.as_str(), "{" | ":" | "is") {
        return None;
    }
    let mut close = close;
    loop {
        let open = function_body_open(tokens, close)?;
        if !is_return_type_literal(tokens, open) {
            return Some(open);
        }
        close = matching_delimiter(tokens, open, "{", "}")?;
    }
}

fn is_return_type_literal(tokens: &[Token], open: usize) -> bool {
    let Some(previous) = previous_code(tokens, open) else {
        return false;
    };
    match tokens[previous].text.as_str() {
        ":" | "?" => true,
        "is" => previous_code(tokens, previous).is_some_and(|before| {
            is_identifier(&tokens[before].text)
                && !matches!(tokens[before].text.as_str(), "is" | "typeof")
        }),
        _ => false,
    }
}

fn javascript_declaration(
    tokens: &[Token],
    keyword: usize,
    start_line: i64,
) -> Option<PendingFunction> {
    let name_index = next_code(tokens, keyword + 1)?;
    if !is_code(&tokens[name_index]) {
        return None;
    }
    let (name, mut open) = if tokens[name_index].text == "*" {
        let open = next_code(tokens, name_index + 1)?;
        if tokens[open].text != "(" {
            return None;
        }
        (
            anonymous_function_assignment_name(tokens, keyword)
                .unwrap_or_else(|| "(anonymous)".to_owned()),
            open,
        )
    } else {
        if tokens[name_index].text == "(" {
            return None;
        }
        let name = tokens[name_index].text.clone();
        let mut open = next_code(tokens, name_index + 1)?;
        if tokens[open].text == "<" {
            let type_end = matching_delimiter(tokens, open, "<", ">")?;
            open = next_code(tokens, type_end + 1)?;
        } else if is_packed_type_argument(&tokens[open]) {
            open = next_code(tokens, open + 1)?;
        }
        (name, open)
    };
    if tokens[open].text != "(" {
        return None;
    }
    let close = matching_delimiter(tokens, open, "(", ")")?;
    let bodyless_end = bodyless_signature_end(tokens, close);
    let body_open = bodyless_end
        .or_else(|| javascript_function_body_open(tokens, close))?;
    Some(PendingFunction {
        name,
        open,
        parameters_end: close,
        body_open,
        parameters: javascript_parameter_tokens(&tokens[open + 1..close]),
        start_line,
        optimistic_owner: false,
        bodyless_end,
    })
}

fn anonymous_function_assignment_name(tokens: &[Token], keyword: usize) -> Option<String> {
    let mut cursor = previous_code(tokens, keyword)?;
    if tokens[cursor].text == "async" {
        cursor = previous_code(tokens, cursor)?;
    }
    if tokens[cursor].text != "=" {
        return None;
    }
    let name = previous_code(tokens, cursor)?;
    is_identifier(&tokens[name].text).then(|| tokens[name].text.clone())
}

fn parenthesized_arrow(
    tokens: &[Token],
    open: usize,
    start_line: i64,
) -> Option<PendingArrow> {
    let name = arrow_assignment_name(tokens, open)?;
    let close = matching_delimiter(tokens, open, "(", ")")?;
    let arrow = arrow_after_parameters(tokens, close)?;
    let body_start = next_code(tokens, arrow + 1)?;
    let body = if tokens[body_start].text == "{" {
        ArrowBody::Block(body_start)
    } else {
        ArrowBody::Expression
    };
    let start_line = start_line
        + tokens[open..arrow]
            .iter()
            .map(Token::newline_count)
            .sum::<i64>();
    Some(PendingArrow {
        name,
        open,
        parameters_end: close,
        arrow,
        body,
        parameters: javascript_parameter_tokens(&tokens[open + 1..close]),
        start_line,
        branch: is_branch_arrow(tokens, open),
        property: quoted_property_arrow(tokens, open),
    })
}

fn single_arrow(
    tokens: &[Token],
    arrow: usize,
    start_line: i64,
    allow_branch: bool,
) -> Option<PendingSingleArrow> {
    let parameter_index = previous_code(tokens, arrow)?;
    if !is_code(&tokens[parameter_index]) || !is_identifier(&tokens[parameter_index].text) {
        return None;
    }
    let prefix = previous_code(tokens, parameter_index);
    let (name, branch) = match prefix.map(|index| tokens[index].text.as_str()) {
        Some(":") => {
            let equal = prefix.expect("colon prefix");
            if let Some(name) = object_property_name(tokens, equal) {
                (name, false)
            } else if allow_branch && is_ternary_colon(tokens, equal) {
                ("(anonymous)".to_owned(), true)
            } else {
                return None;
            }
        }
        Some("?") => {
            if !allow_branch {
                return None;
            }
            (
                assignment_name_before(tokens, parameter_index)
                    .unwrap_or_else(|| "(anonymous)".to_owned()),
                true,
            )
        }
        Some("(") => ("(anonymous)".to_owned(), false),
        Some("=") => {
            let equal = prefix.expect("assignment prefix");
            let name_index = previous_code(tokens, equal)?;
            if !is_code(&tokens[name_index]) || !is_identifier(&tokens[name_index].text) {
                return None;
            }
            (tokens[name_index].text.clone(), false)
        }
        _ => {
            if root_arrow_before(tokens, parameter_index)
                || !single_arrow_prefix(tokens, parameter_index)
            {
                return None;
            }
            (
                assignment_name_before(tokens, parameter_index)
                    .unwrap_or_else(|| "(anonymous)".to_owned()),
                false,
            )
        }
    };
    Some(PendingSingleArrow {
        name,
        parameter: tokens[parameter_index].text.clone(),
        body_start: next_code(tokens, arrow + 1)?,
        start_line,
        branch,
        early: open_group_depth(tokens, parameter_index) > 0,
    })
}

fn single_arrow_multiline_end(tokens: &[Token], body_start: usize) -> bool {
    let mut parentheses = 0_usize;
    let mut brackets = 0_usize;
    let mut braces = 0_usize;
    let mut angles = 0_usize;
    let mut newline = false;
    for index in body_start..tokens.len() {
        let token = &tokens[index];
        let at_root = parentheses == 0 && brackets == 0 && braces == 0 && angles == 0;
        if token.is_newline() || token.newline_count() > 0 {
            if at_root {
                newline = true;
            }
            continue;
        }
        if !is_code(token) {
            continue;
        }
        let text = token.text.as_str();
        if at_root && newline {
            if matches!(text, ")" | "]" | "," | ";" | "}") || starts_statement(token) {
                return true;
            }
            newline = false;
        }
        match text {
            "(" => parentheses += 1,
            "[" => brackets += 1,
            "{" => braces += 1,
            ")" if parentheses > 0 => parentheses -= 1,
            "]" if brackets > 0 => brackets -= 1,
            "}" if braces > 0 => braces -= 1,
            "<" if is_type_argument_open(tokens, index) => angles += 1,
            ">" if angles > 0 => angles -= 1,
            ")" | "]" | "}" | ";" | "," if at_root => return false,
            _ => {}
        }
    }
    false
}

fn single_arrow_prefix(tokens: &[Token], parameter: usize) -> bool {
    let Some(prefix) = previous_code(tokens, parameter) else {
        return true;
    };
    if tokens[prefix].kind == TokenKind::JsxMarkup && tokens[prefix].text.ends_with('{') {
        return true;
    }
    let text = tokens[prefix].text.as_str();
    if text == "=>" {
        return false;
    }
    if matches!(text, "return" | "yield" | "await" | "async") {
        return true;
    }
    !can_end_expression(&tokens[prefix]) && !matches!(text, "." | "?." | "new")
}

fn root_arrow_before(tokens: &[Token], parameter: usize) -> bool {
    let mut parentheses = 0_usize;
    let mut brackets = 0_usize;
    let mut braces = 0_usize;
    for index in (0..parameter).rev() {
        if !is_code(&tokens[index]) {
            continue;
        }
        let text = tokens[index].text.as_str();
        let at_root = parentheses == 0 && brackets == 0 && braces == 0;
        if at_root && text == "=>" {
            return true;
        }
        if at_root && matches!(text, ";" | "{" | "}" | "return" | "throw" | "case") {
            return false;
        }
        match text {
            ")" => parentheses += 1,
            "(" => parentheses = parentheses.saturating_sub(1),
            "]" => brackets += 1,
            "[" => brackets = brackets.saturating_sub(1),
            "}" => braces += 1,
            "{" => braces = braces.saturating_sub(1),
            _ => {}
        }
    }
    false
}

fn assignment_name_before(tokens: &[Token], parameter: usize) -> Option<String> {
    let mut parentheses = 0_usize;
    let mut brackets = 0_usize;
    let mut braces = 0_usize;
    for index in (0..parameter).rev() {
        if !is_code(&tokens[index]) {
            continue;
        }
        let text = tokens[index].text.as_str();
        let at_root = parentheses == 0 && brackets == 0 && braces == 0;
        match text {
            ")" => parentheses += 1,
            "(" => {
                if parentheses == 0 {
                    return None;
                }
                parentheses -= 1;
                if parentheses == 0 && brackets == 0 && braces == 0
                    && previous_code(tokens, index).is_some_and(|before| {
                        is_identifier(&tokens[before].text)
                            || matches!(tokens[before].text.as_str(), ")" | "]" | ">")
                    })
                {
                    return None;
                }
            }
            "]" => brackets += 1,
            "[" => {
                if brackets == 0 {
                    return None;
                }
                brackets -= 1;
            }
            "}" => braces += 1,
            "{" => {
                if braces == 0 {
                    return None;
                }
                braces -= 1;
            }
            "=" if at_root => {
                let name_index = previous_code(tokens, index)?;
                if !is_code(&tokens[name_index]) || !is_identifier(&tokens[name_index].text) {
                    return None;
                }
                return Some(tokens[name_index].text.clone());
            }
            "=>" | ";" | "return" | "throw" | "case" | "else" | "do" if at_root => {
                return None;
            }
            _ => {}
        }
    }
    None
}

fn is_branch_arrow(tokens: &[Token], open: usize) -> bool {
    let Some(previous) = previous_code(tokens, open) else {
        return false;
    };
    tokens[previous].text == "?"
        || (tokens[previous].text == ":" && is_ternary_colon(tokens, previous))
}

fn is_ternary_colon(tokens: &[Token], colon: usize) -> bool {
    let mut depth = 0_usize;
    for index in (0..colon).rev() {
        if !is_code(&tokens[index]) {
            continue;
        }
        match tokens[index].text.as_str() {
            ")" | "]" | "}" => depth += 1,
            "(" | "[" | "{" => {
                if depth == 0 {
                    return false;
                }
                depth -= 1;
            }
            "?" if depth == 0 => return true,
            "=" | ";" if depth == 0 => return false,
            _ => {}
        }
    }
    false
}

fn object_property_name(tokens: &[Token], colon: usize) -> Option<String> {
    let key = previous_code(tokens, colon)?;
    let before_key = previous_code(tokens, key)?;
    if !matches!(tokens[before_key].text.as_str(), "{" | ",") {
        return None;
    }
    let text = tokens[key].text.as_str();
    if is_identifier(text) {
        Some(text.to_owned())
    } else {
        Some("(anonymous)".to_owned())
    }
}

fn arrow_assignment_name(tokens: &[Token], open: usize) -> Option<String> {
    let equal = generic_arrow_prefix(tokens, open)
        .flatten()
        .or_else(|| previous_code(tokens, open))?;
    let equal = unwrap_async_prefix(tokens, Some(equal))?;
    if tokens[equal].text == "?" {
        return Some("(anonymous)".to_owned());
    }
    if tokens[equal].text == ":" {
        if let Some(name) = object_property_name(tokens, equal) {
            return Some(name);
        }
        return is_ternary_colon(tokens, equal).then(|| "(anonymous)".to_owned());
    }
    if tokens[equal].text != "=" {
        return None;
    }
    if let Some(name) = typed_assignment_name(tokens, equal) {
        return Some(name);
    }
    let name_index = previous_code(tokens, equal)?;
    if !is_code(&tokens[name_index]) || !is_identifier(&tokens[name_index].text) {
        return None;
    }
    Some(tokens[name_index].text.clone())
}

fn unwrap_async_prefix(tokens: &[Token], prefix: Option<usize>) -> Option<usize> {
    let prefix = prefix?;
    if tokens[prefix].text == "async" {
        previous_code(tokens, prefix)
    } else {
        Some(prefix)
    }
}

fn generic_arrow_prefix(tokens: &[Token], open: usize) -> Option<Option<usize>> {
    let previous = previous_code(tokens, open)?;
    if is_packed_type_argument(&tokens[previous]) {
        return Some(previous_code(tokens, previous));
    }
    if tokens[previous].text != ">" {
        return None;
    }
    let type_open = matching_type_argument_open(tokens, previous)?;
    if !is_type_argument_open(tokens, type_open) {
        return None;
    }
    Some(previous_code(tokens, type_open))
}

fn typed_assignment_name(tokens: &[Token], equal: usize) -> Option<String> {
    let mut parentheses = 0_usize;
    let mut brackets = 0_usize;
    let mut braces = 0_usize;
    let mut angles = 0_usize;
    for index in (0..equal).rev() {
        if !is_code(&tokens[index]) {
            continue;
        }
        let at_root = parentheses == 0 && brackets == 0 && braces == 0 && angles == 0;
        match tokens[index].text.as_str() {
            ")" => parentheses += 1,
            "(" => parentheses = parentheses.saturating_sub(1),
            "]" => brackets += 1,
            "[" => brackets = brackets.saturating_sub(1),
            "}" => braces += 1,
            "{" => braces = braces.saturating_sub(1),
            ">" => angles += 1,
            "<" => angles = angles.saturating_sub(1),
            ":" if at_root => {
                let mut key = previous_code(tokens, index)?;
                if tokens[key].text == "?" && tokens[key].optional {
                    key = previous_code(tokens, key)?;
                }
                let before_key = previous_code(tokens, key)?;
                let declaration = matches!(
                    tokens[before_key].text.as_str(),
                    "const" | "let" | "var"
                );
                if !declaration && !is_class_field_annotation(tokens, index) {
                    return None;
                }
                let name = tokens[key].text.strip_suffix('?').unwrap_or(&tokens[key].text);
                return Some(if is_identifier(name) {
                    name.to_owned()
                } else {
                    "(anonymous)".to_owned()
                });
            }
            "=" | ";" if at_root => return None,
            _ => {}
        }
    }
    None
}

fn is_identifier(token: &str) -> bool {
    let mut characters = token.chars();
    characters
        .next()
        .is_some_and(|character| character.is_alphabetic() || character == '_' || character == '$')
        && characters.all(|character| {
            character.is_alphanumeric() || character == '_' || character == '$'
        })
}

fn arrow_after_parameters(tokens: &[Token], close: usize) -> Option<usize> {
    let mut index = next_code(tokens, close + 1)?;
    if tokens[index].text == "=>" {
        return Some(index);
    }
    if tokens[index].text != ":" {
        return None;
    }

    let alternate = is_alternate_parenthesized(tokens, close);
    let type_start = next_code(tokens, index + 1)?;
    let colon = index;
    let arrow = if tokens[type_start].text == "{" {
        let type_close = matching_delimiter(tokens, type_start, "{", "}")?;
        let arrow = next_code(tokens, type_close + 1)?;
        (tokens[arrow].text == "=>").then_some(arrow)
    } else {
        let mut depth = 0usize;
        let mut result = None;
        while index < tokens.len() {
            if !is_code(&tokens[index]) {
                index += 1;
                continue;
            }
            match tokens[index].text.as_str() {
                "=>" if depth == 0 => {
                    if is_type_function_arrow(tokens, index, type_start) {
                        index += 1;
                        continue;
                    }
                    result = Some(index);
                    break;
                }
                "{" if depth == 0 && is_return_type_literal(tokens, index) => {
                    index = matching_delimiter(tokens, index, "{", "}")? + 1;
                    continue;
                }
                ";" | "}" if depth == 0 => break,
                "(" | "[" | "{" | "<" | "${" => depth += 1,
                ")" | "]" | "}" | ">" => depth = depth.saturating_sub(1),
                _ => {}
            }
            index += 1;
        }
        result
    };
    let arrow = arrow?;
    if !alternate
        && is_ternary_colon(tokens, colon)
        && !has_following_ternary_colon(tokens, arrow)
    {
        return None;
    }
    Some(arrow)
}

fn is_type_function_arrow(tokens: &[Token], arrow: usize, type_start: usize) -> bool {
    if next_code(tokens, arrow + 1)
        .is_some_and(|next| tokens[next].text == "{")
    {
        return false;
    }
    let Some(close) = previous_code(tokens, arrow) else {
        return false;
    };
    if tokens[close].text != ")" {
        return false;
    }
    let mut depth = 0_usize;
    let mut open = None;
    for index in (0..close).rev() {
        if !is_code(&tokens[index]) {
            continue;
        }
        match tokens[index].text.as_str() {
            ")" => depth += 1,
            "(" => {
                if depth == 0 {
                    open = Some(index);
                    break;
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    let Some(open) = open else {
        return false;
    };
    if open == type_start {
        return true;
    }
    previous_code(tokens, open)
        .is_some_and(|previous| tokens[previous].text == "new")
}

fn is_alternate_parenthesized(tokens: &[Token], close: usize) -> bool {
    let mut depth = 0_usize;
    let mut open = None;
    for index in (0..close).rev() {
        if !is_code(&tokens[index]) {
            continue;
        }
        match tokens[index].text.as_str() {
            ")" => depth += 1,
            "(" => {
                if depth == 0 {
                    open = Some(index);
                    break;
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    let Some(open) = open else {
        return false;
    };
    let Some(previous) = previous_code(tokens, open) else {
        return false;
    };
    tokens[previous].text == ":" && is_ternary_colon(tokens, previous)
}

fn has_following_ternary_colon(tokens: &[Token], arrow: usize) -> bool {
    let mut depth = 0_usize;
    let mut ternaries = 0_usize;
    for token in &tokens[arrow + 1..] {
        if !is_code(token) {
            continue;
        }
        match token.text.as_str() {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => {
                if depth == 0 {
                    return false;
                }
                depth -= 1;
            }
            "?" if depth == 0 => ternaries += 1,
            ":" if depth == 0 => {
                if ternaries == 0 {
                    return true;
                }
                ternaries -= 1;
            }
            ";" if depth == 0 => return false,
            _ => {}
        }
    }
    false
}

struct BindingFrame {
    closing: &'static str,
    initializing: bool,
}

struct BindingParameterParser {
    frames: Vec<BindingFrame>,
    expression_brackets: Vec<&'static str>,
    previous: String,
    in_parameter_type: bool,
    generic_depth: usize,
    defaults: i64,
    conditions: i64,
    full: Vec<String>,
    display: Vec<String>,
}

impl BindingParameterParser {
    fn new() -> Self {
        Self {
            frames: vec![BindingFrame {
                closing: ")",
                initializing: false,
            }],
            expression_brackets: Vec::new(),
            previous: String::new(),
            in_parameter_type: false,
            generic_depth: 0,
            defaults: 0,
            conditions: 0,
            full: Vec::new(),
            display: Vec::new(),
        }
    }

    fn add_parameter(&mut self, token: &str) {
        append_full_parameter(&mut self.full, token);
        self.display.push(token.to_owned());
    }

    fn count_condition(&mut self, token: &Token) {
        let text = token.text.as_str();
        if !is_js_condition(text)
            || token.member_name
            || token.optional
            || token.ignored_condition
            || self.in_parameter_type
            || self.generic_depth > 0
        {
            return;
        }
        let member = matches!(self.previous.as_str(), "." | "?.")
            && text
                .chars()
                .next()
                .is_some_and(|character| character.is_alphabetic());
        if !member {
            self.conditions += 1;
        }
    }

    fn read_parameter(&mut self, token: &Token, initializing: bool, root_separator: bool) {
        let text = token.text.as_str();
        if (initializing && !root_separator) || text == "(" {
            return;
        }
        let at_root = self.frames.len() == 1 && self.expression_brackets.is_empty();
        match text {
            "," if root_separator && self.generic_depth == 0 => {
                self.in_parameter_type = false;
                if !self.full.is_empty() {
                    self.add_parameter(",");
                }
            }
            ":" if at_root => self.in_parameter_type = true,
            "<" => self.generic_depth += 1,
            ">" => self.generic_depth = self.generic_depth.saturating_sub(1),
            _ => {
                if !matches!(text, "*" | "+" | "-" | "/" | "%" | "=" | ".")
                    && self.generic_depth == 0
                    && !self.in_parameter_type
                {
                    let name = text.replace('?', "");
                    if is_identifier(&name) {
                        self.add_parameter(&name);
                    }
                }
            }
        }
    }

    fn read_token(&mut self, token: &Token) {
        let text = token.text.as_str();
        let initializing = self
            .frames
            .last()
            .is_some_and(|frame| frame.initializing)
            || !self.expression_brackets.is_empty();
        let root_separator = text == ","
            && self.frames.len() == 1
            && self.expression_brackets.is_empty();
        if text == "this" && self.previous.is_empty() {
            self.in_parameter_type = true;
        }
        if matches!(text, "{" | "[")
            && self.frames.len() == 1
            && self.expression_brackets.is_empty()
            && !initializing
            && !self.in_parameter_type
        {
            self.add_parameter(if text == "{" { "{}" } else { "[]" });
        }
        self.count_condition(token);

        if !self.expression_brackets.is_empty() {
            if let Some(closing) = bracket_closing(text) {
                self.expression_brackets.push(closing);
            } else if self.expression_brackets.last().copied() == Some(text) {
                self.expression_brackets.pop();
            }
        } else if self
            .frames
            .last()
            .is_some_and(|frame| frame.closing == text)
        {
            self.frames.pop();
        } else if text == "," {
            if let Some(frame) = self.frames.last_mut() {
                frame.initializing = false;
            }
        } else if self
            .frames
            .last()
            .is_some_and(|frame| frame.initializing)
            || matches!(text, "(" | "${")
            || (text == "["
                && self
                    .frames
                    .last()
                    .is_some_and(|frame| frame.closing == "}")
                && matches!(self.previous.as_str(), "" | "{" | ","))
        {
            if let Some(closing) = bracket_closing(text) {
                self.expression_brackets.push(closing);
            }
        } else if matches!(text, "[" | "{") {
            self.frames.push(BindingFrame {
                closing: if text == "[" { "]" } else { "}" },
                initializing: false,
            });
        } else if text == "=" {
            self.defaults += 1;
            if let Some(frame) = self.frames.last_mut() {
                frame.initializing = true;
            }
        }

        if !self.frames.is_empty() {
            self.previous = text.to_owned();
            self.read_parameter(token, initializing, root_separator);
            if (initializing && !root_separator) || text == "(" {
                self.display.push(text.to_owned());
            }
        }
    }
}

fn bracket_closing(text: &str) -> Option<&'static str> {
    match text {
        "(" => Some(")"),
        "[" => Some("]"),
        "{" | "${" => Some("}"),
        _ => None,
    }
}

fn append_full_parameter(parameters: &mut Vec<String>, token: &str) {
    if parameters.is_empty() {
        parameters.push(token.to_owned());
    } else if token == "," {
        parameters.push(String::new());
    } else if let Some(last) = parameters.last_mut() {
        last.push(' ');
        last.push_str(token);
    }
}

fn has_root_binding_pattern(tokens: &[Token]) -> bool {
    let mut depth = 0_i64;
    let mut segment_start = true;
    for token in tokens {
        if !is_code(token) {
            continue;
        }
        let text = token.text.as_str();
        if segment_start && matches!(text, "{" | "[") {
            return true;
        }
        match text {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth = (depth - 1).max(0),
            "," if depth == 0 => {
                segment_start = true;
                continue;
            }
            _ => {}
        }
        segment_start = false;
    }
    false
}

fn binding_parameter_tokens(tokens: &[Token]) -> ParameterList {
    let mut parser = BindingParameterParser::new();
    for token in tokens.iter().filter(|token| is_code(token)) {
        parser.read_token(token);
    }
    ParameterList {
        full: parser.full,
        display: parser.display,
        defaults: parser.defaults,
        conditions: parser.conditions,
        legacy: None,
    }
}

fn declaration_binding_defaults(tokens: &[Token], keyword: usize) -> Option<(usize, i64)> {
    let mut open = next_code(tokens, keyword + 1)?;
    if matches!(tokens[keyword].text.as_str(), "catch" | "for") && tokens[open].text == "(" {
        open = next_code(tokens, open + 1)?;
        if matches!(tokens[open].text.as_str(), "const" | "let" | "var") {
            return None;
        }
    }
    if !matches!(tokens[open].text.as_str(), "{" | "[") {
        return None;
    }
    let (opening, closing) = if tokens[open].text == "{" { ("{", "}") } else { ("[", "]") };
    let close = matching_delimiter(tokens, open, opening, closing)?;
    Some((open, binding_parameter_tokens(&tokens[open..=close]).defaults))
}

fn assignment_binding_defaults(tokens: &[Token], open: usize) -> Option<i64> {
    if tokens[open].text == "[" && computed_member_bracket(tokens, open) {
        return None;
    }
    if function_parameter_binding(tokens, open) {
        return None;
    }
    let (opening, closing) = if tokens[open].text == "{" { ("{", "}") } else { ("[", "]") };
    let close = matching_delimiter(tokens, open, opening, closing)?;
    if next_code(tokens, close + 1).is_none_or(|next| tokens[next].text != "=") {
        return None;
    }
    Some(binding_parameter_tokens(&tokens[open..=close]).defaults)
}

fn computed_member_bracket(tokens: &[Token], open: usize) -> bool {
    let Some(previous) = previous_code(tokens, open) else {
        return false;
    };
    let text = tokens[previous].text.as_str();
    if matches!(text, ")" | "]" | "?." | "this" | "super") {
        return true;
    }
    is_identifier(text)
        && !matches!(
            text,
            "return" | "throw" | "case" | "delete" | "void" | "typeof" | "new"
                | "in" | "of" | "instanceof" | "yield" | "await" | "else" | "do"
                | "const" | "let" | "var" | "function" | "if" | "for" | "while"
                | "catch" | "switch" | "with" | "true" | "false" | "null"
        )
}

fn function_parameter_binding(tokens: &[Token], open: usize) -> bool {
    let Some(outer_open) = previous_code(tokens, open) else {
        return false;
    };
    if tokens[outer_open].text != "(" {
        return false;
    }
    let Some(outer_close) = matching_delimiter(tokens, outer_open, "(", ")") else {
        return false;
    };
    let Some(after) = next_code(tokens, outer_close + 1) else {
        return false;
    };
    if tokens[after].text == "=>" {
        return true;
    }
    if tokens[after].text != "{" {
        return false;
    }
    let Some(before) = previous_code(tokens, outer_open) else {
        return false;
    };
    !matches!(
        tokens[before].text.as_str(),
        "if" | "for" | "while" | "switch" | "catch" | "with"
    )
}

fn javascript_parameter_tokens(tokens: &[Token]) -> ParameterList {
    let tokens = without_this_receiver(tokens);
    if has_root_binding_pattern(tokens) || has_annotated_default(tokens) {
        return binding_parameter_tokens(tokens);
    }
    if tokens.iter().any(|token| {
        matches!(token.text.as_str(), "{" | "[" | "<" | ">" | "=>")
    }) {
        return legacy_parameter_tokens(tokens);
    }

    let mut result = ParameterList::default();
    let mut segment_start = 0;
    let mut depth = 0_i64;
    let mut index = 0;
    while index <= tokens.len() {
        let at_end = index == tokens.len();
        if !at_end && !is_code(&tokens[index]) {
            index += 1;
            continue;
        }
        if !at_end {
            match tokens[index].text.as_str() {
                "(" => depth += 1,
                ")" => depth = (depth - 1).max(0),
                "," if depth == 0 => {
                    if !append_simple_parameter(&tokens[segment_start..index], &mut result) {
                        return legacy_parameter_tokens(tokens);
                    }
                    result.display.push(",".to_owned());
                    segment_start = index + 1;
                }
                _ => {}
            }
        }
        if at_end && !append_simple_parameter(&tokens[segment_start..index], &mut result) {
            return legacy_parameter_tokens(tokens);
        }
        index += 1;
    }
    result
}

fn without_this_receiver(tokens: &[Token]) -> &[Token] {
    let Some(first) = next_code(tokens, 0) else {
        return tokens;
    };
    if tokens[first].text != "this" {
        return tokens;
    }
    let Some(colon) = next_code(tokens, first + 1) else {
        return tokens;
    };
    if tokens[colon].text != ":" {
        return tokens;
    }
    let mut depth = 0_usize;
    for index in colon + 1..tokens.len() {
        if !is_code(&tokens[index]) {
            continue;
        }
        match tokens[index].text.as_str() {
            "(" | "[" | "{" | "<" | "${" => depth += 1,
            ")" | "]" | "}" | ">" => depth = depth.saturating_sub(1),
            "," if depth == 0 => return &tokens[index + 1..],
            _ => {}
        }
    }
    &tokens[tokens.len()..]
}

fn has_annotated_default(tokens: &[Token]) -> bool {
    let mut depth = 0_usize;
    let mut annotated = false;
    let mut default = false;
    for token in tokens.iter().filter(|token| is_code(token)) {
        match token.text.as_str() {
            "(" | "[" | "{" | "<" => depth += 1,
            ")" | "]" | "}" | ">" => depth = depth.saturating_sub(1),
            ":" if depth == 0 => annotated = true,
            "=" if depth == 0 => default = true,
            _ => {}
        }
    }
    annotated && default
}

fn append_simple_parameter(tokens: &[Token], result: &mut ParameterList) -> bool {
    let code: Vec<&Token> = tokens
        .iter()
        .filter(|token| is_code(token) && token.text != "\\")
        .collect();
    let Some(first) = code.first() else {
        return false;
    };
    let binding_name = first.text.strip_suffix('?').unwrap_or(&first.text);
    if !is_identifier(binding_name) {
        return false;
    }
    let binding_token = Token::new(binding_name);

    let mut depth = 0_i64;
    let mut colon = None;
    let mut equal = None;
    for (index, token) in code.iter().enumerate() {
        match token.text.as_str() {
            "(" => depth += 1,
            ")" => depth = (depth - 1).max(0),
            ":" if depth == 0 && equal.is_none() && colon.is_none() => colon = Some(index),
            "=" if depth == 0 && equal.is_none() => equal = Some(index),
            _ => {}
        }
    }
    let binding_end = colon.or(equal).unwrap_or(code.len());
    if binding_end > 2 || (binding_end == 2 && code[1].text != "?") {
        return false;
    }

    let mut display_tokens = Vec::new();
    for (index, token) in code.iter().enumerate() {
        let in_binding = match colon {
            Some(colon) => index < colon,
            None => index < equal.unwrap_or(code.len()),
        };
        let in_default = equal.is_some_and(|equal| index > equal);
        let display_token = if index == 0 && in_binding {
            &binding_token
        } else {
            *token
        };
        if in_default || (in_binding && display_token.text != "?") {
            display_tokens.push(display_token);
        }
    }
    if display_tokens.is_empty() {
        return false;
    }

    let binding = binding_name.to_owned();
    if result.full.is_empty() {
        result.full.push(binding);
    } else {
        result.full.push(format!(" {binding}"));
    }
    result.defaults += i64::from(equal.is_some());
    let mut previous = None;
    for token in display_tokens {
        if is_js_condition(&token.text)
            && !token.member_name
            && !token.optional
            && !matches!(previous, Some(".") | Some("?."))
        {
            result.conditions += 1;
        }
        previous = Some(token.text.as_str());
        result.display.push(token.text.clone());
    }
    true
}

fn is_js_condition(text: &str) -> bool {
    matches!(text, "if" | "for" | "while" | "catch" | "&&" | "||" | "??" | "case" | "?")
}

fn apply_parameters(context: &mut AnalysisContext, parameters: ParameterList) {
    context.add_to_long_name(" (");
    if let Some(legacy) = parameters.legacy {
        for parameter in &legacy {
            context.parameter(parameter, None);
        }
        if !parameters.full.is_empty() {
            context.current_function.full_parameters = parameters.full;
        }
    } else {
        for token in parameters.display {
            context.add_to_long_name(&format!(" {token}"));
        }
        context.current_function.full_parameters = parameters.full;
        context.add_condition(parameters.defaults);
    }
    context.add_to_long_name(" )");
}

fn apply_anonymous_parameters(
    context: &mut AnalysisContext,
    parameters: ParameterList,
    property: bool,
) {
    if property {
        context.add_to_long_name(" (");
        if let Some(legacy) = &parameters.legacy {
            for parameter in legacy {
                context.parameter(parameter, None);
            }
        } else {
            for token in &parameters.display {
                context.add_to_long_name(&format!(" {token}"));
            }
        }
        context.add_to_long_name(" )");
    }
    if let Some(legacy) = parameters.legacy {
        context.current_function.full_parameters = if parameters.full.is_empty() {
            legacy
        } else {
            parameters.full
        };
    } else {
        context.current_function.full_parameters = parameters.full;
        context.add_condition(parameters.conditions + parameters.defaults);
    }
}

fn quoted_property_arrow(tokens: &[Token], open: usize) -> bool {
    let Some(colon) = previous_code(tokens, open) else {
        return false;
    };
    if tokens[colon].text != ":" {
        return false;
    }
    let Some(key) = previous_code(tokens, colon) else {
        return false;
    };
    let Some(before_key) = previous_code(tokens, key) else {
        return false;
    };
    matches!(tokens[before_key].text.as_str(), "{" | ",")
        && !is_identifier(&tokens[key].text)
}

fn mapped_type_display_tokens(tokens: &[Token]) -> Vec<String> {
    let mut result = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        if tokens[index].text != "[" || !is_code(&tokens[index]) {
            index += 1;
            continue;
        }
        let Some(close) = matching_delimiter(tokens, index, "[", "]") else {
            index += 1;
            continue;
        };
        if tokens[index + 1..close]
            .iter()
            .any(|token| is_code(token) && token.text == "in")
        {
            result.extend(
                tokens[index + 1..=close]
                    .iter()
                    .filter(|token| is_code(token))
                    .map(|token| token.text.clone()),
            );
        }
        index = close + 1;
    }
    result
}

fn legacy_parameter_tokens(tokens: &[Token]) -> ParameterList {
    let mut legacy = Vec::new();
    let mut full = Vec::new();
    let mut segment_start = 0;
    let mut index = 0;
    let mut depth = 0usize;

    while index <= tokens.len() {
        let at_end = index == tokens.len();
        if !at_end && !is_code(&tokens[index]) {
            index += 1;
            continue;
        }
        if !at_end {
            match tokens[index].text.as_str() {
                "(" | "[" | "{" | "<" => depth += 1,
                ")" | "]" | "}" | ">" => depth = depth.saturating_sub(1),
                "," if depth == 0 => {
                    append_parameter(
                        &tokens[segment_start..index],
                        &mut legacy,
                        &mut full,
                    );
                    legacy.push(",".to_owned());
                    full.push(",".to_owned());
                    segment_start = index + 1;
                }
                _ => {}
            }
        }
        if at_end {
            append_parameter(
                &tokens[segment_start..index],
                &mut legacy,
                &mut full,
            );
        }
        index += 1;
    }
    if legacy.len() == full.len() {
        full.clear();
    }
    ParameterList {
        legacy: Some(legacy),
        full,
        ..ParameterList::default()
    }
}

fn append_parameter(tokens: &[Token], output: &mut Vec<String>, full: &mut Vec<String>) {
    let mut depth = 0usize;
    let mut colon = None;
    let mut default_equal = None;
    for (index, token) in tokens.iter().enumerate() {
        if !is_code(token) {
            continue;
        }
        if depth == 0 {
            if token.text == "=" && default_equal.is_none() {
                default_equal = Some(index);
            } else if token.text == ":" && default_equal.is_none() && colon.is_none() {
                colon = Some(index);
            }
        }
        match token.text.as_str() {
            "(" | "[" | "{" | "<" => depth += 1,
            ")" | "]" | "}" | ">" => depth = depth.saturating_sub(1),
            _ => {}
        }
    }

    let Some(colon) = colon else {
        extend_parameter_tokens(tokens, output, full);
        return;
    };

    extend_parameter_tokens(&tokens[..colon], output, full);
    output.extend(mapped_type_display_tokens(&tokens[colon + 1..]));
    if let Some(equal) = default_equal.filter(|equal| *equal > colon) {
        extend_parameter_tokens(&tokens[equal..], output, full);
    }
}

fn extend_parameter_tokens(tokens: &[Token], output: &mut Vec<String>, full: &mut Vec<String>) {
    for token in tokens.iter().filter(|token| is_code(token)) {
        if token.text == "\\" {
            continue;
        }
        let text = token
            .text
            .strip_suffix('?')
            .filter(|name| is_identifier(name))
            .unwrap_or(&token.text)
            .to_owned();
        output.push(text.clone());
        full.push(text);
    }
}
