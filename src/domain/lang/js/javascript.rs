use super::{expression, signatures, statements, states, type_annotation};

use crate::core::model::FunctionInfo;
use crate::domain::context::AnalysisContext;
use crate::domain::lang::ReaderSpec;
use crate::lex::{Token, tokenize_javascript, tokenize_tsx};

use expression::JsToken;
use signatures::{
    arrow_type_parameter_bounds, constructor_has_function_type, is_arrow_parameter_group,
    is_generator_method, is_grouped_property_value, return_type_colon,
};
use statements::ImpliedSemicolons;
use states::TsMachine;
use type_annotation::{
    TypeAliasContext, TypeArguments, followed_by_new_statement, packed_type_arguments,
};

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

fn is_structure_keyword(text: &str) -> bool {
    matches!(
        text,
        "else"
            | "do"
            | "switch"
            | "try"
            | "finally"
            | "break"
            | "continue"
            | "with"
            | "if"
            | "elseif"
            | "for"
            | "while"
            | "catch"
            | "case"
            | "new"
    )
}

fn is_name_keyword(text: &str) -> bool {
    // Everything in structure_keywords except reserved_operators ('new'), plus 'function'.
    matches!(
        text,
        "else"
            | "do"
            | "switch"
            | "try"
            | "finally"
            | "break"
            | "continue"
            | "with"
            | "if"
            | "elseif"
            | "for"
            | "while"
            | "catch"
            | "case"
            | "function"
    )
}

fn is_marked_punctuation(text: &str) -> bool {
    matches!(text, "?" | ":" | "." | "?.")
}

fn is_special_token(text: &str) -> bool {
    is_marked_punctuation(text) || is_name_keyword(text) || matches!(text, "(" | "type" | "export")
}

fn ends_a_number(token: &str) -> bool {
    token.chars().next().is_some_and(|c| c.is_ascii_digit())
        && token.chars().all(|c| c.is_ascii_digit() || c == '_')
}

fn mapped_type_modifier(tokens: &[JsToken]) -> bool {
    for tok in tokens {
        if !tok.is_whitespace() && !tok.is_comment() {
            return matches!(tok.text.as_str(), ":" | ";" | "}");
        }
    }
    false
}

fn has_class_field_annotations(filename: &str) -> bool {
    let lower = filename.to_ascii_lowercase();
    lower.ends_with(".ts") || lower.ends_with(".tsx")
}

fn emit_token(
    tok: &JsToken,
    machine: &mut TsMachine,
    implied: &mut ImpliedSemicolons,
    context: &mut AnalysisContext,
) {
    // Fast direct path (no hooks, no token recording, no nested template interpolation):
    // zero `Token` allocation and zero `String` clones!
    if context.hooks.is_empty() && !context.record_tokens && tok.interpolation_tokens.is_empty() {
        match tok.kind {
            crate::lex::TokenKind::Whitespace => return,
            crate::lex::TokenKind::Newline => {
                context.process_newline_direct();
                return;
            }
            crate::lex::TokenKind::Comment => {
                context.process_comment_direct(&tok.text);
                return;
            }
            _ => {}
        }
        let skip_condition = tok.kind == crate::lex::TokenKind::JsxMarkup
            || tok.flags.member_name
            || tok.flags.mapped_question
            || tok.flags.arrow_type_param
            || tok.flags.optional
            || tok.raw_optional
            || tok.ignored_condition;
        let was_newline = context.newline;
        if context.process_code_direct_flagged(&tok.text, true, skip_condition) {
            let saved_newline = context.newline;
            context.newline = was_newline;
            machine.step(tok, context);
            context.newline = saved_newline;
        }
        return;
    }
    let out = tok.to_token();
    if out.is_whitespace() || out.is_newline() || out.is_comment() {
        let _ = context.process_token_ref(&out);
        return;
    }
    if context.record_tokens {
        let tok_line = context.current_line + out.newline_count();
        if implied.step(tok, tok_line, &mut machine.signals) {
            context.record_implied_semicolon();
        }
    }
    let was_newline = context.newline;
    if context.process_token_ref(&out).is_some() {
        let saved_newline = context.newline;
        context.newline = was_newline;
        machine.step(tok, context);
        context.newline = saved_newline;
        if machine.just_ended_formals {
            context.mark_formal_end();
        }
    }
}

fn apply_type_member_name(machine: &TsMachine, mut tok: JsToken) -> JsToken {
    if machine.class_field_annotations && machine.type_literal_context() {
        tok.flags.member_name = true;
    }
    tok
}

fn read_type_arguments(
    arguments: Option<TypeArguments>,
    tok: &JsToken,
    machine: &TsMachine,
) -> (Option<TypeArguments>, bool, bool) {
    if let Some(mut args) = arguments {
        let simple = args.simple;
        let (keep, closed) = args.step(tok);
        let next = keep.then_some(args);
        return (next, closed, simple);
    }
    if tok.text == "<" {
        let next = machine.type_argument_context().then(TypeArguments::new);
        return (next, false, false);
    }
    let packed_closed =
        packed_type_arguments(&tok.text, tok.flags.jsx_markup) && machine.type_argument_context();
    (None, packed_closed, true)
}

/// Exact port of Python `TypeScriptReader.preprocess` + `TypeScriptStates` execution.
pub fn analyze(
    filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let class_field_annotations = has_class_field_annotations(filename);
    let mut machine = TsMachine::new(class_field_annotations);
    let mut implied = ImpliedSemicolons::new();

    let js_tokens: Vec<JsToken> = tokens.into_iter().map(JsToken::from_owned).collect();
    let len = js_tokens.len();

    let mut line_start = false;
    let mut member_access = false;
    let mut before_dot = String::new();
    let mut keyword: Option<JsToken> = None;
    let mut type_alias: Option<TypeAliasContext> = None;
    let mut type_arguments: Option<TypeArguments> = None;

    let mut index = 0_usize;
    while index < len {
        let mut tok = js_tokens[index].clone();
        index += 1;

        if let Some(alias) = type_alias.as_mut()
            && alias.step(&tok)
        {
            type_alias = None;
        }

        if !tok.is_whitespace() {
            if let Some(mut kw) = keyword.take() {
                let first = tok.text.chars().next();
                if matches!(tok.text.as_str(), ":" | "=")
                    || (matches!(first, Some('(' | '<'))
                        && machine.member_name_context(Some(&tok.text)))
                {
                    kw.flags.member_name = true;
                }
                let kw = apply_type_member_name(&machine, kw);
                emit_token(&kw, &mut machine, &mut implied, context);
            }

            if tok.text == "new"
                && machine.last_token_text() == Some("*")
                && machine.active_as_class()
            {
                line_start = false;
                if is_generator_method(&js_tokens[index..], machine.active_ternary_depth()) {
                    tok.flags.member_name = true;
                }
                emit_token(&tok, &mut machine, &mut implied, context);
                continue;
            }

            if line_start && !tok.is_comment() {
                line_start = false;
                machine.end_before_line_token(&tok, context);
            }

            if machine.has_ended_signatures() && !tok.is_comment() {
                if tok.text == "?" && class_field_annotations && machine.pending_async_parameter() {
                    machine.pop_ended_signature_only();
                    member_access = false;
                    let follower = js_tokens[index..]
                        .iter()
                        .find(|item| !item.is_whitespace() && !item.is_comment())
                        .map(|item| item.text.as_str());
                    if matches!(follower, Some(":" | "," | ")")) {
                        tok.flags.optional = true;
                    } else {
                        machine.begin_grouped_async_expression_on_active(context);
                    }
                    emit_token(&tok, &mut machine, &mut implied, context);
                    continue;
                }
                machine.end_signature_before_pop(&tok, context);
            }

            if type_arguments.is_none()
                && !member_access
                && !is_special_token(&tok.text)
                && !tok.text.starts_with('<')
            {
                emit_token(&tok, &mut machine, &mut implied, context);
                continue;
            }

            if type_alias.as_ref().is_some_and(|a| a.in_body) {
                type_arguments = None;
            } else if class_field_annotations {
                if tok.text == "type" && type_alias.is_none() {
                    type_alias = Some(TypeAliasContext::new());
                }
                if type_arguments.is_some() || tok.text.starts_with('<') {
                    let (next_args, closes, simple) =
                        read_type_arguments(type_arguments.take(), &tok, &machine);
                    type_arguments = next_args;
                    if closes {
                        line_start = followed_by_new_statement(&js_tokens[index..], simple);
                        member_access = false;
                        if line_start {
                            tok.flags.type_arg_end = true;
                        }
                        emit_token(&tok, &mut machine, &mut implied, context);
                        continue;
                    }
                }
            }

            if member_access && is_structure_keyword(&tok.text) {
                tok.flags.member_name = true;
                member_access = false;
            } else if is_marked_punctuation(&tok.text) {
                if tok.text == ":" {
                    let (is_cond, ends_arrow) = machine.conditional_colon();
                    if is_cond {
                        tok.flags.conditional_colon = true;
                        tok.flags.ends_arrow_body = ends_arrow;
                    }
                }
                member_access = matches!(tok.text.as_str(), "." | "?.");
                if tok.text == "?" && class_field_annotations {
                    if machine.optional_member_context() || machine.return_type_question() {
                        tok.flags.optional = true;
                    } else if matches!(machine.last_token_text(), Some("]" | "+" | "-")) {
                        if mapped_type_modifier(&js_tokens[index..]) {
                            tok.flags.mapped_question = true;
                            tok.flags.optional = true;
                            tok.flags.member_name = true;
                        }
                        emit_token(&tok, &mut machine, &mut implied, context);
                        continue;
                    }
                } else if tok.text == ":" && machine.last_token_text() == Some(")") {
                    if let Some((depth, unambiguous)) = machine.return_annotation_context() {
                        if unambiguous {
                            tok.flags.return_type_colon = true;
                        } else {
                            if return_type_colon(&js_tokens[index..], depth) {
                                tok.flags.return_type_colon = true;
                            }
                            emit_token(&tok, &mut machine, &mut implied, context);
                            continue;
                        }
                    }
                } else if member_access {
                    before_dot = if tok.text == "." {
                        machine.last_token_text().unwrap_or("").to_owned()
                    } else {
                        String::new()
                    };
                }
            } else if tok.text == "<"
                && class_field_annotations
                && machine.active_prev_token() == "new"
            {
                if constructor_has_function_type(&js_tokens[index..]) {
                    tok.flags.constructor_type_open = true;
                }
                emit_token(&tok, &mut machine, &mut implied, context);
                continue;
            } else if tok.text == "<"
                && machine.last_token_text() == Some("async")
                && class_field_annotations
            {
                if let Some(ternary_depth) = machine.generic_async_arrow_ternary()
                    && let Some((_, formal_open)) =
                        arrow_type_parameter_bounds(&js_tokens[index..], ternary_depth, false)
                {
                    tok.flags.arrow_type_param = true;
                    tok.flags.member_name = true;
                    emit_token(&tok, &mut machine, &mut implied, context);
                    for offset in 0..formal_open {
                        let mut item = js_tokens[index + offset].clone();
                        if item.is_newline() || item.is_comment() {
                            emit_token(&item, &mut machine, &mut implied, context);
                        } else if !item.is_whitespace() {
                            item.flags.arrow_type_param = true;
                            item.flags.member_name = true;
                            emit_token(&item, &mut machine, &mut implied, context);
                        }
                    }
                    let mut open_tok = js_tokens[index + formal_open].clone();
                    open_tok.flags.arrow_param_open = true;
                    emit_token(&open_tok, &mut machine, &mut implied, context);
                    index += formal_open + 1;
                    continue;
                }
                emit_token(&tok, &mut machine, &mut implied, context);
                continue;
            } else if tok.text == "("
                && matches!(machine.last_token_text(), Some(":" | "=" | "async" | ">"))
            {
                let previous = machine.last_token_text().unwrap_or("").to_owned();
                let property_ternary = if matches!(previous.as_str(), ":" | "async") {
                    machine.pending_property_arrow_ternary()
                } else {
                    None
                };
                let arrow_ternary = property_ternary.or_else(|| {
                    if previous != ":" {
                        machine.parameter_initializer_arrow_ternary(&previous)
                    } else {
                        None
                    }
                });
                if let Some(ternary_depth) = arrow_ternary {
                    if previous == ":" {
                        if is_grouped_property_value(&js_tokens[index..]) {
                            machine.clear_active_property_function_name();
                        }
                    } else if is_arrow_parameter_group(
                        &js_tokens[index..],
                        class_field_annotations,
                        ternary_depth,
                    ) {
                        tok.flags.arrow_param_open = true;
                    } else if property_ternary.is_some() {
                        machine.clear_active_property_function_name();
                    }
                    emit_token(&tok, &mut machine, &mut implied, context);
                    continue;
                }
            } else {
                if member_access && !tok.is_comment() {
                    member_access = false;
                }
                if is_name_keyword(&tok.text) {
                    keyword = Some(tok);
                    continue;
                }
            }

            if tok.text == "<"
                && class_field_annotations
                && matches!(
                    machine.last_token_text(),
                    None | Some("(" | "[" | "," | "=" | "async" | "return" | "default" | "?" | ":")
                )
            {
                let init_ternary = if machine.last_token_text() == Some("=") {
                    machine.parameter_initializer_arrow_ternary("=")
                } else {
                    None
                };
                if init_ternary.is_some() || machine.active_is_global() {
                    let ternary_depth =
                        init_ternary.unwrap_or_else(|| machine.active_ternary_depth());
                    if let Some((type_close, formal_open)) =
                        arrow_type_parameter_bounds(&js_tokens[index..], ternary_depth, true)
                    {
                        tok.flags.arrow_type_param = true;
                        tok.flags.member_name = true;
                        emit_token(&tok, &mut machine, &mut implied, context);
                        for offset in 0..formal_open {
                            let mut item = js_tokens[index + offset].clone();
                            if item.is_newline() || item.is_comment() {
                                emit_token(&item, &mut machine, &mut implied, context);
                            } else if !item.is_whitespace() {
                                if offset < type_close {
                                    item.flags.arrow_type_param = true;
                                    item.flags.member_name = true;
                                }
                                emit_token(&item, &mut machine, &mut implied, context);
                            }
                        }
                        if init_ternary.is_some() {
                            let mut open_tok = js_tokens[index + formal_open].clone();
                            open_tok.flags.arrow_param_open = true;
                            emit_token(&open_tok, &mut machine, &mut implied, context);
                            index += formal_open + 1;
                        } else {
                            index += formal_open;
                        }
                        continue;
                    }
                }
            }

            emit_token(&tok, &mut machine, &mut implied, context);
        } else if tok.is_newline() {
            if let Some(kw) = keyword.take() {
                let kw = apply_type_member_name(&machine, kw);
                emit_token(&kw, &mut machine, &mut implied, context);
            }
            if member_access && ends_a_number(&before_dot) {
                member_access = false;
            }
            if machine.has_expression_arrows() || machine.awaiting_function_body() {
                line_start = true;
            }
            emit_token(&tok, &mut machine, &mut implied, context);
        }
    }

    if let Some(kw) = keyword.take() {
        let kw = apply_type_member_name(&machine, kw);
        emit_token(&kw, &mut machine, &mut implied, context);
    }

    machine.finish(context);
    Ok(())
}

/// Exact port of Python `svelte._Units` for single-stream Svelte component/module tracking.
struct SvelteUnits {
    module: FunctionInfo,
    component: FunctionInfo,
    owner_is_module: bool,
    region_has_code: bool,
    end_line: i64,
    counted_module_line: Option<i64>,
    counted_component_line: Option<i64>,
}

impl SvelteUnits {
    fn new(context: &mut AnalysisContext) -> Self {
        let module = context.global_pseudo_function.clone();
        let mut component = FunctionInfo::new("(component)", context.fileinfo.filename.clone(), 0);
        component.nloc = 0;
        component.token_count = 0;
        component.end_line = 0;
        let mut units = Self {
            module,
            component,
            owner_is_module: false,
            region_has_code: false,
            end_line: 0,
            counted_module_line: None,
            counted_component_line: None,
        };
        units.enter_unit(context, false);
        units
    }

    fn owner_name(&self) -> &'static str {
        if self.owner_is_module {
            "*global*"
        } else {
            "(component)"
        }
    }

    fn sync_from_context(&mut self, context: &AnalysisContext) {
        let target_name = self.owner_name();
        let src = if context.current_function.name == target_name {
            Some(&context.current_function)
        } else if let Some(stacked) = context
            .stacked_functions
            .iter()
            .rev()
            .find(|f| f.name == target_name)
        {
            Some(stacked)
        } else if context.global_pseudo_function.name == target_name {
            Some(&context.global_pseudo_function)
        } else {
            None
        };
        if let Some(f) = src {
            if self.owner_is_module {
                self.module = f.clone();
            } else {
                self.component = f.clone();
            }
        }
    }

    fn owner_nloc(&mut self, context: &AnalysisContext) -> i64 {
        self.sync_from_context(context);
        if self.owner_is_module {
            self.module.nloc
        } else {
            self.component.nloc
        }
    }

    fn enter_unit(&mut self, context: &mut AnalysisContext, to_module: bool) {
        let prev_global_name = context.global_pseudo_function.name.clone();
        let unit = if to_module {
            self.module.clone()
        } else {
            self.component.clone()
        };
        if context.current_function.name == prev_global_name {
            context.current_function = unit.clone();
        }
        context.global_pseudo_function = unit;
    }

    fn switch(
        &mut self,
        to_module: bool,
        last_line: i64,
        line: (i64, i64),
        context: &mut AnalysisContext,
    ) -> bool {
        if to_module == self.owner_is_module {
            return false;
        }
        self.end_region(last_line, line, context);
        self.owner_is_module = to_module;
        self.enter_unit(context, to_module);
        true
    }

    fn first_code(&mut self, line: i64, shared: bool, context: &mut AnalysisContext) {
        self.region_has_code = true;
        let owner_name = self.owner_name();
        if context.current_function.name == owner_name {
            let counted = if self.owner_is_module {
                self.counted_module_line
            } else {
                self.counted_component_line
            };
            if shared && counted != Some(line) {
                context.current_function.nloc += 1;
            }
            if !self.owner_is_module && context.current_function.start_line == 0 {
                context.current_function.start_line = line;
            }
            self.sync_from_context(context);
        }
    }

    fn end_region(&mut self, last_line: i64, line: (i64, i64), context: &AnalysisContext) {
        if self.region_has_code {
            self.sync_from_context(context);
            let owner_nloc = if self.owner_is_module {
                self.module.nloc
            } else {
                self.component.nloc
            };
            if owner_nloc - line.1 > last_line - line.0 {
                if self.owner_is_module {
                    self.counted_module_line = Some(last_line);
                } else {
                    self.counted_component_line = Some(last_line);
                }
            }
            if !self.owner_is_module {
                self.end_line = last_line;
            }
        }
        self.region_has_code = false;
    }

    fn finish(
        &mut self,
        last_line: i64,
        line: (i64, i64),
        machine: &mut TsMachine,
        context: &mut AnalysisContext,
    ) {
        self.end_region(last_line, line, context);
        machine.finish_root_only(context);
        self.sync_from_context(context);
        if context.current_function.name == "(component)" {
            self.component = context.current_function.clone();
        } else if let Some(stacked) = context
            .stacked_functions
            .iter()
            .rev()
            .find(|f| f.name == "(component)")
        {
            self.component = stacked.clone();
        }
        self.component.end_line = self.end_line;
        if self.component.start_line != 0 && !context.forgive_global {
            context.fileinfo.function_list.push(self.component.clone());
        }
        context.current_function = self.module.clone();
        context.global_pseudo_function = self.module.clone();
        context.stacked_functions.clear();
        context.nesting_stack.clear();
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_svelte_token(
    tok: &JsToken,
    machine: &mut TsMachine,
    implied: &mut ImpliedSemicolons,
    forced_semi: &mut bool,
    units: &mut SvelteUnits,
    newlines: &mut i64,
    first: &mut bool,
    line: &mut (i64, i64),
    context: &mut AnalysisContext,
) -> bool {
    let out = tok.to_token();
    if out.is_newline() {
        *newlines += 1;
        let _ = context.process_token_ref(&out);
        return false;
    }
    if out.is_whitespace() {
        let _ = context.process_token_ref(&out);
        return false;
    }
    if out.is_comment() {
        let comment_lines = out.text.lines().count().saturating_sub(1) as i64;
        *newlines += comment_lines;
        let _ = context.process_token_ref(&out);
        return context.generated_code;
    }

    if *first {
        *first = false;
        units.first_code(context.current_line, *newlines == 0, context);
    }
    if *newlines > 0 {
        *line = (context.current_line, units.owner_nloc(context));
        *newlines = 0;
    }

    if context.record_tokens {
        let tok_line = context.current_line + out.newline_count();
        let implied_semi = implied.step(tok, tok_line, &mut machine.signals);
        if *forced_semi || implied_semi {
            *forced_semi = false;
            context.record_implied_semicolon();
        }
    } else {
        *forced_semi = false;
    }

    let was_newline = context.newline;
    if context.process_token_ref(&out).is_some() {
        let saved_newline = context.newline;
        context.newline = was_newline;
        machine.step(tok, context);
        context.newline = saved_newline;
        if machine.just_ended_formals {
            context.mark_formal_end();
        }
    }
    context.generated_code
}

/// Single-stream Svelte analysis matching Python `SvelteReader.preprocess` + `_Units`.
pub(crate) fn analyze_svelte_stream(
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut machine = TsMachine::new(false);
    let mut implied = ImpliedSemicolons::new();
    let mut units = SvelteUnits::new(context);

    // Flatten `<script ...>` and `</script>` tags into Switch markers + their internal newlines
    // so the lookahead slice matches Python's `SvelteReader.generate_tokens` stream exactly.
    let mut js_tokens: Vec<JsToken> = Vec::with_capacity(tokens.len() + 16);
    for tok in tokens {
        if tok.text.starts_with("<script") || tok.text == "</script>" {
            let nl_count = tok.newline_count();
            js_tokens.push(JsToken::from_owned(tok));
            for _ in 0..nl_count {
                js_tokens.push(JsToken::from_owned(Token::newline()));
            }
        } else {
            js_tokens.push(JsToken::from_owned(tok));
        }
    }

    let len = js_tokens.len();
    let mut line_start = false;
    let mut member_access = false;
    let mut before_dot = String::new();
    let mut keyword: Option<JsToken> = None;
    let mut type_alias: Option<TypeAliasContext> = None;
    let mut type_arguments: Option<TypeArguments> = None;

    let mut newlines: i64 = 1;
    let mut first = true;
    let mut line: (i64, i64) = (1, 0);
    let mut forced_semi = false;

    let statement_start_tok = JsToken {
        text: "script".to_owned(),
        kind: crate::lex::TokenKind::Code,
        flags: Default::default(),
        raw_optional: false,
        ignored_condition: false,
        space_before: false,
        interpolation_tokens: Vec::new(),
    };

    let mut index = 0_usize;
    while index < len {
        let mut tok = js_tokens[index].clone();
        index += 1;

        if tok.text.starts_with("<script") || tok.text == "</script>" {
            if let Some(kw) = keyword.take() {
                let kw = apply_type_member_name(&machine, kw);
                if emit_svelte_token(
                    &kw,
                    &mut machine,
                    &mut implied,
                    &mut forced_semi,
                    &mut units,
                    &mut newlines,
                    &mut first,
                    &mut line,
                    context,
                ) {
                    break;
                }
            }
            let to_module = if tok.text == "</script>" {
                machine.end_before_line_token(&statement_start_tok, context);
                forced_semi = true;
                false
            } else {
                let is_ts = matches!(
                    super::markup::script_lang(&tok.text).as_str(),
                    "ts" | "tsx" | "typescript"
                );
                machine.class_field_annotations = is_ts;
                super::markup::is_module_script(&tok.text)
            };
            if units.switch(to_module, context.current_line - newlines, line, context) {
                first = true;
                line = (context.current_line, units.owner_nloc(context));
            }
            continue;
        }

        if let Some(alias) = type_alias.as_mut()
            && alias.step(&tok)
        {
            type_alias = None;
        }

        let class_field_annotations = machine.class_field_annotations;
        if !tok.is_whitespace() {
            if let Some(mut kw) = keyword.take() {
                let first_ch = tok.text.chars().next();
                if matches!(tok.text.as_str(), ":" | "=")
                    || (matches!(first_ch, Some('(' | '<'))
                        && machine.member_name_context(Some(&tok.text)))
                {
                    kw.flags.member_name = true;
                }
                let kw = apply_type_member_name(&machine, kw);
                if emit_svelte_token(
                    &kw,
                    &mut machine,
                    &mut implied,
                    &mut forced_semi,
                    &mut units,
                    &mut newlines,
                    &mut first,
                    &mut line,
                    context,
                ) {
                    break;
                }
            }

            if tok.text == "new"
                && machine.last_token_text() == Some("*")
                && machine.active_as_class()
            {
                line_start = false;
                if is_generator_method(&js_tokens[index..], machine.active_ternary_depth()) {
                    tok.flags.member_name = true;
                }
                if emit_svelte_token(
                    &tok,
                    &mut machine,
                    &mut implied,
                    &mut forced_semi,
                    &mut units,
                    &mut newlines,
                    &mut first,
                    &mut line,
                    context,
                ) {
                    break;
                }
                continue;
            }

            if line_start && !tok.is_comment() {
                line_start = false;
                machine.end_before_line_token(&tok, context);
            }

            if machine.has_ended_signatures() && !tok.is_comment() {
                if tok.text == "?" && class_field_annotations && machine.pending_async_parameter() {
                    machine.pop_ended_signature_only();
                    member_access = false;
                    let follower = js_tokens[index..]
                        .iter()
                        .find(|item| !item.is_whitespace() && !item.is_comment())
                        .map(|item| item.text.as_str());
                    if matches!(follower, Some(":" | "," | ")")) {
                        tok.flags.optional = true;
                    } else {
                        machine.begin_grouped_async_expression_on_active(context);
                    }
                    if emit_svelte_token(
                        &tok,
                        &mut machine,
                        &mut implied,
                        &mut forced_semi,
                        &mut units,
                        &mut newlines,
                        &mut first,
                        &mut line,
                        context,
                    ) {
                        break;
                    }
                    continue;
                }
                machine.end_signature_before_pop(&tok, context);
            }

            if type_arguments.is_none()
                && !member_access
                && !is_special_token(&tok.text)
                && !tok.text.starts_with('<')
            {
                if emit_svelte_token(
                    &tok,
                    &mut machine,
                    &mut implied,
                    &mut forced_semi,
                    &mut units,
                    &mut newlines,
                    &mut first,
                    &mut line,
                    context,
                ) {
                    break;
                }
                continue;
            }

            if type_alias.as_ref().is_some_and(|a| a.in_body) {
                type_arguments = None;
            } else if class_field_annotations {
                if tok.text == "type" && type_alias.is_none() {
                    type_alias = Some(TypeAliasContext::new());
                }
                if type_arguments.is_some() || tok.text.starts_with('<') {
                    let (next_args, closes, simple) =
                        read_type_arguments(type_arguments.take(), &tok, &machine);
                    type_arguments = next_args;
                    if closes {
                        line_start = followed_by_new_statement(&js_tokens[index..], simple);
                        member_access = false;
                        if line_start {
                            tok.flags.type_arg_end = true;
                        }
                        if emit_svelte_token(
                            &tok,
                            &mut machine,
                            &mut implied,
                            &mut forced_semi,
                            &mut units,
                            &mut newlines,
                            &mut first,
                            &mut line,
                            context,
                        ) {
                            break;
                        }
                        continue;
                    }
                }
            }

            if member_access && is_structure_keyword(&tok.text) {
                tok.flags.member_name = true;
                member_access = false;
            } else if is_marked_punctuation(&tok.text) {
                if tok.text == ":" {
                    let (is_cond, ends_arrow) = machine.conditional_colon();
                    if is_cond {
                        tok.flags.conditional_colon = true;
                        tok.flags.ends_arrow_body = ends_arrow;
                    }
                }
                member_access = matches!(tok.text.as_str(), "." | "?.");
                if tok.text == "?" && class_field_annotations {
                    if machine.optional_member_context() || machine.return_type_question() {
                        tok.flags.optional = true;
                    } else if matches!(machine.last_token_text(), Some("]" | "+" | "-")) {
                        if mapped_type_modifier(&js_tokens[index..]) {
                            tok.flags.mapped_question = true;
                            tok.flags.optional = true;
                            tok.flags.member_name = true;
                        }
                        if emit_svelte_token(
                            &tok,
                            &mut machine,
                            &mut implied,
                            &mut forced_semi,
                            &mut units,
                            &mut newlines,
                            &mut first,
                            &mut line,
                            context,
                        ) {
                            break;
                        }
                        continue;
                    }
                } else if tok.text == ":" && machine.last_token_text() == Some(")") {
                    if let Some((depth, unambiguous)) = machine.return_annotation_context() {
                        if unambiguous {
                            tok.flags.return_type_colon = true;
                        } else {
                            if return_type_colon(&js_tokens[index..], depth) {
                                tok.flags.return_type_colon = true;
                            }
                            if emit_svelte_token(
                                &tok,
                                &mut machine,
                                &mut implied,
                                &mut forced_semi,
                                &mut units,
                                &mut newlines,
                                &mut first,
                                &mut line,
                                context,
                            ) {
                                break;
                            }
                            continue;
                        }
                    }
                } else if member_access {
                    before_dot = if tok.text == "." {
                        machine.last_token_text().unwrap_or("").to_owned()
                    } else {
                        String::new()
                    };
                }
            } else if tok.text == "<"
                && class_field_annotations
                && machine.active_prev_token() == "new"
            {
                if constructor_has_function_type(&js_tokens[index..]) {
                    tok.flags.constructor_type_open = true;
                }
                if emit_svelte_token(
                    &tok,
                    &mut machine,
                    &mut implied,
                    &mut forced_semi,
                    &mut units,
                    &mut newlines,
                    &mut first,
                    &mut line,
                    context,
                ) {
                    break;
                }
                continue;
            } else if tok.text == "<"
                && machine.last_token_text() == Some("async")
                && class_field_annotations
            {
                if let Some(ternary_depth) = machine.generic_async_arrow_ternary()
                    && let Some((_, formal_open)) =
                        arrow_type_parameter_bounds(&js_tokens[index..], ternary_depth, false)
                {
                    tok.flags.arrow_type_param = true;
                    tok.flags.member_name = true;
                    let mut stop = emit_svelte_token(
                        &tok,
                        &mut machine,
                        &mut implied,
                        &mut forced_semi,
                        &mut units,
                        &mut newlines,
                        &mut first,
                        &mut line,
                        context,
                    );
                    for offset in 0..formal_open {
                        if stop {
                            break;
                        }
                        let mut item = js_tokens[index + offset].clone();
                        if item.is_newline() || item.is_comment() {
                            stop = emit_svelte_token(
                                &item,
                                &mut machine,
                                &mut implied,
                                &mut forced_semi,
                                &mut units,
                                &mut newlines,
                                &mut first,
                                &mut line,
                                context,
                            );
                        } else if !item.is_whitespace() {
                            item.flags.arrow_type_param = true;
                            item.flags.member_name = true;
                            stop = emit_svelte_token(
                                &item,
                                &mut machine,
                                &mut implied,
                                &mut forced_semi,
                                &mut units,
                                &mut newlines,
                                &mut first,
                                &mut line,
                                context,
                            );
                        }
                    }
                    if stop {
                        break;
                    }
                    let mut open_tok = js_tokens[index + formal_open].clone();
                    open_tok.flags.arrow_param_open = true;
                    if emit_svelte_token(
                        &open_tok,
                        &mut machine,
                        &mut implied,
                        &mut forced_semi,
                        &mut units,
                        &mut newlines,
                        &mut first,
                        &mut line,
                        context,
                    ) {
                        break;
                    }
                    index += formal_open + 1;
                    continue;
                }
                if emit_svelte_token(
                    &tok,
                    &mut machine,
                    &mut implied,
                    &mut forced_semi,
                    &mut units,
                    &mut newlines,
                    &mut first,
                    &mut line,
                    context,
                ) {
                    break;
                }
                continue;
            } else if tok.text == "("
                && matches!(machine.last_token_text(), Some(":" | "=" | "async" | ">"))
            {
                let previous = machine.last_token_text().unwrap_or("").to_owned();
                let property_ternary = if matches!(previous.as_str(), ":" | "async") {
                    machine.pending_property_arrow_ternary()
                } else {
                    None
                };
                let arrow_ternary = property_ternary.or_else(|| {
                    if previous != ":" {
                        machine.parameter_initializer_arrow_ternary(&previous)
                    } else {
                        None
                    }
                });
                if let Some(ternary_depth) = arrow_ternary {
                    if previous == ":" {
                        if is_grouped_property_value(&js_tokens[index..]) {
                            machine.clear_active_property_function_name();
                        }
                    } else if is_arrow_parameter_group(
                        &js_tokens[index..],
                        class_field_annotations,
                        ternary_depth,
                    ) {
                        tok.flags.arrow_param_open = true;
                    } else if property_ternary.is_some() {
                        machine.clear_active_property_function_name();
                    }
                    if emit_svelte_token(
                        &tok,
                        &mut machine,
                        &mut implied,
                        &mut forced_semi,
                        &mut units,
                        &mut newlines,
                        &mut first,
                        &mut line,
                        context,
                    ) {
                        break;
                    }
                    continue;
                }
            } else {
                if member_access && !tok.is_comment() {
                    member_access = false;
                }
                if is_name_keyword(&tok.text) {
                    keyword = Some(tok);
                    continue;
                }
            }

            if tok.text == "<"
                && class_field_annotations
                && matches!(
                    machine.last_token_text(),
                    None | Some("(" | "[" | "," | "=" | "async" | "return" | "default" | "?" | ":")
                )
            {
                let init_ternary = if machine.last_token_text() == Some("=") {
                    machine.parameter_initializer_arrow_ternary("=")
                } else {
                    None
                };
                if init_ternary.is_some() || machine.active_is_global() {
                    let ternary_depth =
                        init_ternary.unwrap_or_else(|| machine.active_ternary_depth());
                    if let Some((type_close, formal_open)) =
                        arrow_type_parameter_bounds(&js_tokens[index..], ternary_depth, true)
                    {
                        tok.flags.arrow_type_param = true;
                        tok.flags.member_name = true;
                        let mut stop = emit_svelte_token(
                            &tok,
                            &mut machine,
                            &mut implied,
                            &mut forced_semi,
                            &mut units,
                            &mut newlines,
                            &mut first,
                            &mut line,
                            context,
                        );
                        for offset in 0..formal_open {
                            if stop {
                                break;
                            }
                            let mut item = js_tokens[index + offset].clone();
                            if item.is_newline() || item.is_comment() {
                                stop = emit_svelte_token(
                                    &item,
                                    &mut machine,
                                    &mut implied,
                                    &mut forced_semi,
                                    &mut units,
                                    &mut newlines,
                                    &mut first,
                                    &mut line,
                                    context,
                                );
                            } else if !item.is_whitespace() {
                                if offset < type_close {
                                    item.flags.arrow_type_param = true;
                                    item.flags.member_name = true;
                                }
                                stop = emit_svelte_token(
                                    &item,
                                    &mut machine,
                                    &mut implied,
                                    &mut forced_semi,
                                    &mut units,
                                    &mut newlines,
                                    &mut first,
                                    &mut line,
                                    context,
                                );
                            }
                        }
                        if stop {
                            break;
                        }
                        if init_ternary.is_some() {
                            let mut open_tok = js_tokens[index + formal_open].clone();
                            open_tok.flags.arrow_param_open = true;
                            if emit_svelte_token(
                                &open_tok,
                                &mut machine,
                                &mut implied,
                                &mut forced_semi,
                                &mut units,
                                &mut newlines,
                                &mut first,
                                &mut line,
                                context,
                            ) {
                                break;
                            }
                            index += formal_open + 1;
                        } else {
                            index += formal_open;
                        }
                        continue;
                    }
                }
            }

            if emit_svelte_token(
                &tok,
                &mut machine,
                &mut implied,
                &mut forced_semi,
                &mut units,
                &mut newlines,
                &mut first,
                &mut line,
                context,
            ) {
                break;
            }
        } else if tok.is_newline() {
            if let Some(kw) = keyword.take() {
                let kw = apply_type_member_name(&machine, kw);
                if emit_svelte_token(
                    &kw,
                    &mut machine,
                    &mut implied,
                    &mut forced_semi,
                    &mut units,
                    &mut newlines,
                    &mut first,
                    &mut line,
                    context,
                ) {
                    break;
                }
            }
            if member_access && ends_a_number(&before_dot) {
                member_access = false;
            }
            if machine.has_expression_arrows() || machine.awaiting_function_body() {
                line_start = true;
            }
            if emit_svelte_token(
                &tok,
                &mut machine,
                &mut implied,
                &mut forced_semi,
                &mut units,
                &mut newlines,
                &mut first,
                &mut line,
                context,
            ) {
                break;
            }
        }
    }

    if !context.generated_code
        && let Some(kw) = keyword.take()
    {
        let kw = apply_type_member_name(&machine, kw);
        let _ = emit_svelte_token(
            &kw,
            &mut machine,
            &mut implied,
            &mut forced_semi,
            &mut units,
            &mut newlines,
            &mut first,
            &mut line,
            context,
        );
    }

    units.finish(context.current_line - newlines, line, &mut machine, context);
    Ok(())
}
