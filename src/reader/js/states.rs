use crate::analysis::AnalysisContext;

use super::bindings::{BindingSummary, JavaScriptBindings};
use super::expression::{
    ends_expression, is_declaration_expression_prefix, is_python_identifier_or_dollar,
    parameter_group, starts_statement, JsToken,
};
use super::statements::{opens_object, RuntimeSignals};
use super::type_annotation::{can_take_type_arguments, TypeAnnotationState};

fn is_declaration_word(token: &str) -> bool {
    matches!(
        token,
        "declare"
            | "type"
            | "interface"
            | "abstract"
            | "class"
            | "const"
            | "let"
            | "var"
            | "as"
            | "satisfies"
            | "namespace"
    )
}

fn is_marker_token(token: &str) -> bool {
    matches!(token, "static" | "async" | "new" | "?" | "case" | ":")
}

fn is_member_start(token: Option<&str>) -> bool {
    matches!(
        token,
        None | Some("," | "*" | "async" | "get" | "set")
    )
}

fn is_class_member_start(token: Option<&str>) -> bool {
    matches!(
        token,
        None | Some(
            ";" | "}"
                | "static"
                | "async"
                | "get"
                | "set"
                | "public"
                | "protected"
                | "private"
                | "abstract"
                | "declare"
                | "override"
                | "readonly"
                | "accessor"
        )
    )
}

fn is_class_expression_prefix(token: &str) -> bool {
    matches!(
        token,
        "=" | "&&=" | "||=" | "??=" | "?" | ":" | "&&" | "||" | "??" | ","
    )
}

fn is_function_operand_prefix(token: &str) -> bool {
    matches!(token, "=" | "||" | "&&" | "??" | "?")
}

#[derive(Clone, Debug)]
enum GenericResume {
    Global,
    Function,
}

#[derive(Clone, Debug)]
enum Phase {
    Global,
    Function,
    Dec,
    AfterPossibleAsyncParameter,
    ExpectingFuncOpeningBracket,
    Field,
    ArrowFunction,
    ExpectingConditionAndStatementBlock,
    ExpectingStatementOrBlock,
    BracelessFunctionDeclaration,
    TemplateLiteral,
    SkipDeclaredFunction,
    HandleTypeAlias {
        stage: u8,
        brace_count: usize,
        generic_depth: usize,
        name: Option<JsToken>,
    },
    SkipInterface {
        brace_count: usize,
        started: bool,
    },
    ConsumeGenericTypeParams {
        depth: usize,
        braces: usize,
        resume: GenericResume,
    },
    ReadNamespaceName,
    ReadNamespaceBody {
        name: JsToken,
    },
    CollectComputedName {
        tokens: Vec<String>,
        depth: isize,
    },
    TypeAnnotation(Box<TypeAnnotationState>),
    SubState,
}

#[derive(Clone, Debug)]
enum ReturnAction {
    None,
    BindingCandidate {
        kind: CandidateKind,
        start_complexity: i64,
        track_complexity: bool,
        class_expression: bool,
    },
    EndFunctionBody,
    ConditionCallback,
    StatementBlockCallback,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CandidateKind {
    Pending,
    Catch,
    GroupedObjectMethod,
    Object,
}

#[derive(Clone, Debug)]
struct TsFrame {
    id: usize,
    phase: Phase,
    saved_phase: Box<Phase>,
    return_action: ReturnAction,
    to_exit: bool,

    last_token: Option<JsToken>,
    last_tokens: String,
    function_name: String,
    function_name_is_member: bool,
    started_function: bool,
    signature: bool,
    arrow_only_signature: bool,
    as_object: bool,
    as_class: bool,
    holds_members: bool,
    as_namespace: bool,
    as_namespace_class: bool,
    class_body_pending: usize,
    declaration_binding: Option<bool>,
    getter_setter_prefix: Option<String>,

    ts_declare: bool,
    static_seen: bool,
    async_seen: bool,
    async_signature: bool,
    async_named_prefix: bool,
    prev_token: String,
    prev_token_is_conditional_colon: bool,
    prev_token_type_arg_end: bool,
    generic_prefix: String,
    in_prop_value: bool,
    default_value: bool,
    in_abstract_context: bool,
    condition_kind: Option<String>,
    ternary_depth: usize,
    case_colon_depth: usize,
    expression_body: bool,
    expression_ternary_depth: usize,
    arrow_line: Option<i64>,
    call_group: bool,
    open_groups: usize,
    in_condition: bool,
    pending_type_alias: bool,
    annotating_class_field: bool,
    postfix_operand: bool,
    possible_regex_line: Option<i64>,
    slash_can_close_literal: bool,
    class_async_modifier: bool,
    class_generator_modifier: bool,
    async_function_operand: bool,
    function_operand: bool,
    function_operand_body: bool,
    class_expression_roles: Vec<bool>,

    // Parenthesis group tracking (for return_annotation_context)
    parenthesis_prefix: String,
    parenthesis_prefix_type_arg_end: bool,
    last_group_empty: bool,
    last_group_typed_params: bool,
    has_parenthesis_group: bool,
    empty_parenthesis: bool,
    typed_parameters: bool,

    // Binding tracking
    binding_candidate: Option<JavaScriptBindings>,
    pending_bindings: Option<BindingSummary>,
    confirmed_binding_defaults: i64,
    parameter_bindings: Option<JavaScriptBindings>,
    initializer_reader: Option<Box<TsMachine>>,
    decorated_parameters: bool,
    grouped_object_member: Option<String>,
    arrow_signature: Option<(String, Vec<String>)>,

    // Runtime function flags attached to current started function
    current_fn_async_body: bool,
    current_fn_braceless: bool,
    current_fn_optimistic: bool,
}

impl TsFrame {
    fn new(id: usize) -> Self {
        Self {
            id,
            phase: Phase::Global,
            saved_phase: Box::new(Phase::Global),
            return_action: ReturnAction::None,
            to_exit: false,
            last_token: None,
            last_tokens: String::new(),
            function_name: String::new(),
            function_name_is_member: false,
            started_function: false,
            signature: false,
            arrow_only_signature: false,
            as_object: false,
            as_class: false,
            holds_members: false,
            as_namespace: false,
            as_namespace_class: false,
            class_body_pending: 0,
            declaration_binding: None,
            getter_setter_prefix: None,
            ts_declare: false,
            static_seen: false,
            async_seen: false,
            async_signature: false,
            async_named_prefix: false,
            prev_token: String::new(),
            prev_token_is_conditional_colon: false,
            prev_token_type_arg_end: false,
            generic_prefix: String::new(),
            in_prop_value: false,
            default_value: false,
            in_abstract_context: false,
            condition_kind: None,
            ternary_depth: 0,
            case_colon_depth: 0,
            expression_body: false,
            expression_ternary_depth: 0,
            arrow_line: None,
            call_group: false,
            open_groups: 0,
            in_condition: false,
            pending_type_alias: false,
            annotating_class_field: false,
            postfix_operand: false,
            possible_regex_line: None,
            slash_can_close_literal: false,
            class_async_modifier: false,
            class_generator_modifier: false,
            async_function_operand: false,
            function_operand: false,
            function_operand_body: false,
            class_expression_roles: Vec::new(),
            parenthesis_prefix: String::new(),
            parenthesis_prefix_type_arg_end: false,
            last_group_empty: false,
            last_group_typed_params: false,
            has_parenthesis_group: false,
            empty_parenthesis: false,
            typed_parameters: false,
            binding_candidate: None,
            pending_bindings: None,
            confirmed_binding_defaults: 0,
            parameter_bindings: None,
            initializer_reader: None,
            decorated_parameters: false,
            grouped_object_member: None,
            arrow_signature: None,
            current_fn_async_body: false,
            current_fn_braceless: false,
            current_fn_optimistic: false,
        }
    }

    fn last_text(&self) -> Option<&str> {
        self.last_token.as_ref().map(|t| t.text.as_str())
    }

    fn last_type_arg_end(&self) -> bool {
        self.last_token
            .as_ref()
            .is_some_and(|t| t.flags.type_arg_end)
    }

    fn typed_class_member(&self, class_field_annotations: bool) -> bool {
        self.as_class && !self.in_prop_value && class_field_annotations
    }

    fn ends_field_value(&self, newline: bool) -> bool {
        if !newline {
            return false;
        }
        let Some(tok) = &self.last_token else {
            return false;
        };
        let text = tok.text.trim_start();
        ends_expression(text, tok.flags.type_arg_end)
            || (text == "!" && self.postfix_operand)
            || (self.prev_token == "." && is_python_identifier_or_dollar(text))
    }

    fn starts_class_member(&self, newline: bool) -> bool {
        is_class_member_start(self.last_text()) || self.ends_field_value(newline)
    }

    fn async_arrow_prefix(&self, newline: bool) -> bool {
        (self.last_text() == Some("async") && !newline)
            || self
                .last_token
                .as_ref()
                .is_some_and(|t| t.flags.arrow_type_param)
    }

    fn assertion_operand(&self, newline: bool) -> bool {
        if newline
            || self.prev_token.is_empty()
            || self.declaration_binding == Some(true)
            || self.class_body_pending > 0
        {
            return false;
        }
        let text = self.last_text().unwrap_or("");
        if text == "!" {
            return self.postfix_operand;
        }
        (self.prev_token == "." || !is_declaration_expression_prefix(text))
            && (ends_expression(text, self.last_type_arg_end())
                || is_python_identifier_or_dollar(text))
    }

    fn starts_function_operand(&self, class_field_annotations: bool, newline: bool) -> bool {
        if !class_field_annotations {
            return false;
        }
        let previous = self.last_text().unwrap_or("");
        if previous == "async" {
            return !newline && self.async_function_operand;
        }
        is_function_operand_prefix(previous)
            || (previous == ":" && self.prev_token_is_conditional_colon)
            || (matches!(previous, "return" | "yield" | "throw") && !newline)
    }

    fn opens_members(&self, newline: bool, current_fn_async_body: bool) -> bool {
        if self.class_body_pending > 0 {
            return true;
        }
        if self.last_text() == Some("await")
            && self.prev_token == "await"
            && current_fn_async_body
        {
            return true;
        }
        let Some(prev) = self.last_token.as_ref() else {
            return !self.as_object;
        };
        if prev.text == ":" {
            return self.holds_members;
        }
        if prev.text == "/" {
            return !(newline && self.slash_can_close_literal);
        }
        if newline
            && (prev.text == "!"
                || prev
                    .text
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_alphabetic() || matches!(c, '_' | '$')))
        {
            return false;
        }
        opens_object(prev.text.trim_start(), prev.flags.type_arg_end)
    }

    fn statement_block_start(&self) -> bool {
        matches!(self.prev_token.as_str(), "" | ";")
            && !self.started_function
            && !self.as_object
            && self.binding_candidate.is_none()
            && !self.call_group
            && self.open_groups == 0
            && !self.in_condition
            && self.pending_bindings.is_none()
            && matches!(self.last_tokens.as_str(), "" | ";" | "{")
    }

    fn expression_operand(&self, token: &str) -> bool {
        if !matches!(token, "." | "?." | "(" | "{") {
            return false;
        }
        let Some(bindings) = &self.parameter_bindings else {
            return false;
        };
        let Some(name) = self.last_text() else {
            return false;
        };
        if self.decorated_parameters
            || !bindings.at_root()
            || bindings.in_expression()
            || bindings.in_parameter_type
            || name != bindings.previous
        {
            return false;
        }
        if token == "{" {
            return matches!(name, "&&" | "||") && !self.expression_body;
        }
        !matches!(name, "this" | "new")
            && name
                .chars()
                .next()
                .is_some_and(|c| c.is_alphabetic() || matches!(c, '_' | '$'))
    }
}

/// Complete owned TypeScript/JavaScript state machine matching Python `TypeScriptStates`.
#[derive(Clone, Debug)]
pub struct TsMachine {
    frames: Vec<TsFrame>,
    next_frame_id: usize,
    pub class_field_annotations: bool,
    pub expression_arrows: Vec<usize>,
    pub ended_signatures: Vec<usize>,
    pub signals: RuntimeSignals,
    next_closed_id: u64,
    pub just_ended_formals: bool,
    /// Track async body flag of active function stack (parallel to AnalysisContext).
    async_body_stack: Vec<bool>,
}

impl TsMachine {
    pub fn new(class_field_annotations: bool) -> Self {
        Self {
            frames: vec![TsFrame::new(0)],
            next_frame_id: 1,
            class_field_annotations,
            expression_arrows: Vec::new(),
            ended_signatures: Vec::new(),
            signals: RuntimeSignals::default(),
            next_closed_id: 1,
            just_ended_formals: false,
            async_body_stack: vec![false],
        }
    }

    fn active_idx(&self) -> usize {
        self.frames.len().saturating_sub(1)
    }

    fn active(&self) -> &TsFrame {
        self.frames.last().expect("at least one frame")
    }

    fn active_mut(&mut self) -> &mut TsFrame {
        self.frames.last_mut().expect("at least one frame")
    }

    fn find_frame_idx(&self, id: usize) -> Option<usize> {
        self.frames.iter().position(|f| f.id == id)
    }

    fn current_fn_async_body(&self) -> bool {
        self.async_body_stack.last().copied().unwrap_or(false)
    }

    // ---- Queries invoked by preprocess (matching Python TypeScriptStates) ----

    pub fn last_token_text(&self) -> Option<&str> {
        self.frames.first().and_then(|f| f.last_text())
    }

    pub fn active_last_token_text(&self) -> Option<&str> {
        self.active().last_text()
    }

    pub fn active_prev_token(&self) -> &str {
        &self.active().prev_token
    }

    pub fn active_as_class(&self) -> bool {
        self.active().as_class
    }

    pub fn active_ternary_depth(&self) -> usize {
        self.active().ternary_depth
    }

    pub fn active_is_global(&self) -> bool {
        matches!(self.active().phase, Phase::Global)
    }

    pub fn awaiting_function_body(&self) -> bool {
        matches!(self.active().phase, Phase::ExpectingFuncOpeningBracket)
    }

    pub fn has_expression_arrows(&self) -> bool {
        !self.expression_arrows.is_empty()
    }

    pub fn has_ended_signatures(&self) -> bool {
        !self.ended_signatures.is_empty()
    }

    pub fn type_literal_context(&self) -> bool {
        let frame = self.active();
        match &frame.phase {
            Phase::TypeAnnotation(ann) => ann.in_type_literal(),
            Phase::Dec => frame
                .parameter_bindings
                .as_ref()
                .is_some_and(|b| b.in_type_literal()),
            _ => false,
        }
    }

    pub fn optional_member_context(&self) -> bool {
        let frame = self.active();
        matches!(frame.phase, Phase::Global) && frame.typed_class_member(self.class_field_annotations)
    }

    pub fn return_type_question(&self) -> bool {
        matches!(
            &self.active().phase,
            Phase::TypeAnnotation(ann) if ann.owns_return_type_question()
        )
    }

    pub fn member_name_context(&self, follower: Option<&str>) -> bool {
        let frame = self.active();
        if frame.as_class {
            if let Phase::TypeAnnotation(ann) = &frame.phase {
                if ann.class_member || ann.can_end_class_field() {
                    return true;
                }
            }
        }
        if follower == Some("(") && matches!(frame.phase, Phase::Dec) {
            return !frame.signature
                && matches!(frame.last_text(), Some("{" | ","))
                && frame
                    .parameter_bindings
                    .as_ref()
                    .is_some_and(|b| b.in_object_pattern());
        }
        frame.holds_members
            && matches!(frame.phase, Phase::Global)
            && !frame.in_prop_value
            && !frame.default_value
            && (frame.as_class || is_member_start(frame.last_text()))
    }

    pub fn return_annotation_context(&self) -> Option<(usize, bool)> {
        let frame = self.active();
        if matches!(frame.phase, Phase::Global)
            && frame.last_text() == Some(")")
            && frame.has_parenthesis_group
            && parameter_group(
                if frame.parenthesis_prefix.is_empty() {
                    None
                } else {
                    Some(frame.parenthesis_prefix.as_str())
                },
                frame.parenthesis_prefix_type_arg_end,
            )
        {
            Some((
                frame.ternary_depth,
                frame.last_group_empty || frame.last_group_typed_params,
            ))
        } else {
            None
        }
    }

    pub fn pending_async_parameter(&self) -> bool {
        matches!(self.active().phase, Phase::AfterPossibleAsyncParameter)
    }

    pub fn begin_grouped_async_expression_on_active(&mut self, ctx: &mut AnalysisContext) {
        let idx = self.active_idx();
        self.begin_grouped_async_expression(idx, ctx);
    }

    pub fn type_argument_context(&self) -> bool {
        let frame = self.active();
        let prev = frame.last_token.as_ref();
        if frame.class_body_pending > 0 || (frame.started_function && !frame.expression_body) {
            return false;
        }
        if frame.as_object && !frame.holds_members {
            return false;
        }
        match &frame.phase {
            Phase::Global => {}
            Phase::TypeAnnotation(ann)
                if ann.runtime_assertion && ann.accepts_type_arguments() => {}
            _ => return false,
        }
        if prev.is_some_and(|t| t.text == "!") {
            return frame.postfix_operand;
        }
        can_take_type_arguments(
            prev.map(|t| t.text.as_str()),
            prev.is_some_and(|t| t.flags.jsx_markup),
        )
    }

    pub fn conditional_colon(&self) -> (bool, bool) {
        let frame = self.active();
        if matches!(frame.phase, Phase::Global)
            && frame.ternary_depth > 0
            && frame.last_tokens != "default"
        {
            let ends_arrow =
                frame.expression_body && frame.ternary_depth == frame.expression_ternary_depth;
            (true, ends_arrow)
        } else {
            (false, false)
        }
    }

    /// Returns `(is_some, ternary_depth)` for `generic_async_arrow()`.
    pub fn generic_async_arrow_ternary(&self) -> Option<usize> {
        if let Some(d) = self.parameter_initializer_arrow_ternary("async") {
            return Some(d);
        }
        let frame = self.active();
        if matches!(frame.phase, Phase::Global)
            && frame.prev_token == "async"
            && (!frame.as_object || frame.in_prop_value)
        {
            Some(frame.ternary_depth)
        } else {
            None
        }
    }

    pub fn parameter_initializer_arrow_ternary(&self, previous: &str) -> Option<usize> {
        let init = self.active().initializer_reader.as_ref()?;
        if previous == "=" {
            return init.frames.first().and_then(|f| {
                f.last_token.is_none().then_some(f.ternary_depth)
            });
        }
        let frame = init.active();
        if matches!(frame.phase, Phase::Global)
            && frame.prev_token == previous
            && (previous == "async"
                || (previous == ">"
                    && self.class_field_annotations
                    && frame.generic_prefix == "async"))
        {
            Some(frame.ternary_depth)
        } else {
            None
        }
    }

    pub fn pending_property_arrow_ternary(&self) -> Option<usize> {
        let frame = self.active();
        if !frame.as_object || !frame.in_prop_value || !matches!(frame.phase, Phase::Global) {
            return None;
        }
        let at_property_start =
            !frame.function_name.is_empty() && frame.last_tokens == frame.function_name;
        if self.last_token_text() == Some("async") {
            if !frame.as_class
                && frame.prev_token == "async"
                && (at_property_start || frame.open_groups > 0)
            {
                return Some(frame.ternary_depth);
            }
        } else if at_property_start {
            return Some(frame.ternary_depth);
        }
        None
    }

    pub fn clear_active_property_function_name(&mut self) {
        self.active_mut().function_name.clear();
    }

    // ---- Pre-token hooks invoked by preprocess ----

    pub fn end_before_line_token(&mut self, tok: &JsToken, ctx: &mut AnalysisContext) {
        if let Some(&arrow_id) = self.expression_arrows.last() {
            if let Some(idx) = self.find_frame_idx(arrow_id) {
                self.end_expression_before(idx, tok, ctx);
            }
        } else {
            let idx = self.active_idx();
            if matches!(self.frames[idx].phase, Phase::ExpectingFuncOpeningBracket) {
                self.end_expression_before(idx, tok, ctx);
            }
        }
    }

    pub fn end_signature_before_pop(&mut self, tok: &JsToken, ctx: &mut AnalysisContext) {
        if let Some(frame_id) = self.ended_signatures.pop() {
            if let Some(idx) = self.find_frame_idx(frame_id) {
                self.end_signature_before(idx, tok, ctx);
            }
        }
    }

    pub fn pop_ended_signature_only(&mut self) {
        self.ended_signatures.pop();
    }

    fn end_expression_before(&mut self, idx: usize, tok: &JsToken, ctx: &mut AnalysisContext) {
        let text = tok.text.as_str();
        if matches!(self.frames[idx].phase, Phase::ExpectingFuncOpeningBracket)
            && self.frames[idx].started_function
            && starts_statement(text)
            && text != "{"
        {
            self.discard_signature(idx, ctx);
            if !self.frames[idx].started_function {
                return;
            }
        }
        let is_global = matches!(self.frames[idx].phase, Phase::Global);
        let ends_expr = self.frames[idx]
            .last_token
            .as_ref()
            .is_some_and(|t| ends_expression(&t.text, t.flags.type_arg_end));
        if is_global
            && self.frames[idx].class_body_pending == 0
            && ends_expr
            && starts_statement(text)
        {
            self.end_statement(idx, ctx);
        } else if let Phase::TypeAnnotation(ann) = &self.frames[idx].phase {
            if ann.runtime_assertion && ann.ends_before_line(text) {
                self.end_statement(idx, ctx);
            }
        } else if self.frames[idx].pending_type_alias && ends_expr && starts_statement(text) {
            self.frames[idx].pending_type_alias = false;
            self.frames[idx].phase = Phase::Global;
            self.end_statement(idx, ctx);
        }
    }

    fn end_signature_before(&mut self, idx: usize, tok: &JsToken, ctx: &mut AnalysisContext) {
        let text = tok.text.as_str();
        if text == "{" {
            if self.frames[idx].arrow_only_signature
                && matches!(self.frames[idx].phase, Phase::ExpectingFuncOpeningBracket)
            {
                self.discard_signature(idx, ctx);
                if self.frames[idx].class_body_pending == 0 {
                    self.end_statement(idx, ctx);
                    self.frames[idx].phase = Phase::ExpectingStatementOrBlock;
                }
            }
            return;
        }
        if matches!(text, "=>" | ":")
            || (text == ";" && self.frames[idx].as_object && self.frames[idx].in_abstract_context)
        {
            return;
        }
        if matches!(self.frames[idx].phase, Phase::AfterPossibleAsyncParameter) {
            if text == "?" && self.class_field_annotations {
                return;
            }
            if !follows_async_parameter(tok) {
                self.begin_grouped_async_expression(idx, ctx);
            }
            return;
        }
        self.discard_signature(idx, ctx);
    }

    // ---- Main token dispatch ----

    pub fn step(&mut self, tok: &JsToken, ctx: &mut AnalysisContext) {
        self.just_ended_formals = false;
        let _ = self.step_at(0, tok, ctx, false);
    }

    pub fn finish(&mut self, ctx: &mut AnalysisContext) {
        while let Some(idx) = self.frames.len().checked_sub(1) {
            self.statemachine_before_return(idx, ctx);
            if idx == 0 {
                break;
            }
            let finished = self.frames.pop().expect("non-empty");
            self.on_child_return(idx - 1, finished, ctx);
        }
    }

    /// Close only the root frame's open function (matching Python `TypeScriptReader.__call__` EOF).
    pub fn finish_root_only(&mut self, ctx: &mut AnalysisContext) {
        self.statemachine_before_return(0, ctx);
    }

    fn step_at(
        &mut self,
        idx: usize,
        tok: &JsToken,
        ctx: &mut AnalysisContext,
        is_replay: bool,
    ) -> bool {
        if !is_replay && self.frames[idx].binding_candidate.is_some() {
            if let Some(bc) = self.frames[idx].binding_candidate.as_mut() {
                bc.read_token(&tok.text, false, None);
            }
        }
        let sub_exited = self.dispatch_phase(idx, tok, ctx);
        if sub_exited {
            let saved = (*self.frames[idx].saved_phase).clone();
            self.frames[idx].phase = saved;
            // If a child sub-state exited, pop & run callback.
            if self.frames.len() > idx + 1 {
                let finished = self.frames.pop().expect("child exists");
                self.on_child_return(idx, finished, ctx);
            }
        }
        if idx < self.frames.len() {
            self.frames[idx].last_token = Some(tok.clone());
            self.frames[idx].to_exit
        } else {
            true
        }
    }

    fn dispatch_phase(
        &mut self,
        idx: usize,
        tok: &JsToken,
        ctx: &mut AnalysisContext,
    ) -> bool {
        // Check SubState or TypeAnnotation first without cloning heavy structs.
        if matches!(self.frames[idx].phase, Phase::SubState) {
            if idx + 1 < self.frames.len() {
                return self.step_at(idx + 1, tok, ctx, false);
            }
            return true;
        }
        if matches!(self.frames[idx].phase, Phase::TypeAnnotation(_)) {
            let finished = if let Phase::TypeAnnotation(ann) = &mut self.frames[idx].phase {
                ann.step(tok, Some(ctx))
            } else {
                false
            };
            if finished {
                let Phase::TypeAnnotation(ann) =
                    std::mem::replace(&mut self.frames[idx].phase, Phase::Global)
                else {
                    unreachable!()
                };
                let saved = (*self.frames[idx].saved_phase).clone();
                self.frames[idx].phase = saved;
                if ann.discard_signature
                    && !matches!(
                        ann.saved_token.as_ref().map(|t| t.text.as_str()),
                        Some("{" | "=>")
                    )
                {
                    self.discard_typed_signature(idx, ann.forgiven, ctx);
                }
                let class_field = self.frames[idx].annotating_class_field;
                self.frames[idx].annotating_class_field = false;
                if let Some(saved_tok) = ann.saved_token {
                    if saved_tok.text == "new"
                        && ctx.newline
                        && (class_field
                            || (self.frames[idx].as_class && self.frames[idx].in_prop_value))
                    {
                        self.read_class_new(idx, &saved_tok, true, ctx);
                    } else {
                        let _ = self.step_at(idx, &saved_tok, ctx, true);
                    }
                }
            }
            return false;
        }

        let phase = std::mem::replace(&mut self.frames[idx].phase, Phase::Global);
        match phase {
            Phase::Global => {
                self.frames[idx].phase = Phase::Global;
                self.state_global(idx, tok, ctx);
                false
            }
            Phase::Function => {
                self.frames[idx].phase = Phase::Function;
                self.state_function(idx, tok, ctx);
                false
            }
            Phase::Dec => {
                self.frames[idx].phase = Phase::Dec;
                self.state_dec(idx, tok, ctx);
                false
            }
            Phase::AfterPossibleAsyncParameter => {
                self.frames[idx].phase = Phase::AfterPossibleAsyncParameter;
                self.state_after_possible_async_parameter(idx, tok, ctx);
                false
            }
            Phase::ExpectingFuncOpeningBracket => {
                self.frames[idx].phase = Phase::ExpectingFuncOpeningBracket;
                self.state_expecting_func_opening_bracket(idx, tok, ctx);
                false
            }
            Phase::Field => {
                self.frames[idx].phase = Phase::Field;
                self.state_field(idx, tok, ctx);
                false
            }
            Phase::ArrowFunction => {
                self.frames[idx].phase = Phase::ArrowFunction;
                self.state_arrow_function(idx, tok, ctx);
                false
            }
            Phase::ExpectingConditionAndStatementBlock => {
                self.frames[idx].phase = Phase::ExpectingConditionAndStatementBlock;
                self.state_expecting_condition_and_statement_block(idx, tok, ctx);
                false
            }
            Phase::ExpectingStatementOrBlock => {
                self.frames[idx].phase = Phase::ExpectingStatementOrBlock;
                self.state_expecting_statement_or_block(idx, tok, ctx);
                false
            }
            Phase::BracelessFunctionDeclaration => {
                self.frames[idx].phase = Phase::BracelessFunctionDeclaration;
                self.state_braceless_function_declaration(idx, tok, ctx);
                false
            }
            Phase::TemplateLiteral => {
                if tok.text == "`" {
                    self.frames[idx].phase = Phase::Global;
                } else {
                    self.frames[idx].phase = Phase::TemplateLiteral;
                }
                false
            }
            Phase::SkipDeclaredFunction => {
                if tok.text == ";" || ctx.newline {
                    self.frames[idx].phase = Phase::Global;
                } else {
                    self.frames[idx].phase = Phase::SkipDeclaredFunction;
                }
                false
            }
            Phase::HandleTypeAlias {
                mut stage,
                mut brace_count,
                mut generic_depth,
                mut name,
            } => {
                let text = tok.text.as_str();
                match stage {
                    0 => {
                        self.frames[idx].pending_type_alias = false;
                        if text.chars().next().is_some_and(char::is_alphabetic) {
                            name = Some(tok.clone());
                            stage = 1;
                            self.frames[idx].phase = Phase::HandleTypeAlias {
                                stage,
                                brace_count,
                                generic_depth,
                                name,
                            };
                        } else {
                            self.frames[idx].last_tokens = "type".to_owned();
                            let runtime = text == "=>"
                                || (matches!(text, "(" | "`")
                                    && ctx
                                        .current_function
                                        .parameters()
                                        .iter()
                                        .any(|p| p == "type"));
                            if runtime {
                                self.frames[idx].prev_token = "type".to_owned();
                            }
                            self.frames[idx].phase = Phase::Global;
                            self.state_global(idx, tok, ctx);
                            if !runtime {
                                self.frames[idx].phase = Phase::Global;
                                self.frames.truncate(idx + 1);
                            }
                        }
                    }
                    1 => {
                        if text == "<" {
                            generic_depth = 1;
                            stage = 3;
                            self.frames[idx].phase = Phase::HandleTypeAlias {
                                stage,
                                brace_count,
                                generic_depth,
                                name,
                            };
                        } else if text == "=" {
                            stage = 2;
                            self.frames[idx].phase = Phase::HandleTypeAlias {
                                stage,
                                brace_count,
                                generic_depth,
                                name,
                            };
                        } else if text == ";" {
                            self.frames[idx].phase = Phase::Global;
                        } else {
                            self.frames[idx].last_tokens = "type".to_owned();
                            self.frames[idx].phase = Phase::Global;
                            if let Some(n) = name {
                                self.state_global(idx, &n, ctx);
                            }
                            self.state_global(idx, tok, ctx);
                            // Python `handle_type_alias` returns True here, restoring saved_state (Global).
                            self.frames[idx].phase = Phase::Global;
                            self.frames.truncate(idx + 1);
                        }
                    }
                    2 => {
                        if text == "{" {
                            brace_count = 1;
                            stage = 4;
                            self.frames[idx].phase = Phase::HandleTypeAlias {
                                stage,
                                brace_count,
                                generic_depth,
                                name,
                            };
                        } else if text == ";" || ctx.newline {
                            self.frames[idx].phase = Phase::Global;
                            if text != ";" {
                                self.state_global(idx, tok, ctx);
                            }
                            self.frames[idx].phase = Phase::Global;
                            self.frames.truncate(idx + 1);
                        } else {
                            self.frames[idx].phase = Phase::HandleTypeAlias {
                                stage,
                                brace_count,
                                generic_depth,
                                name,
                            };
                        }
                    }
                    3 => {
                        if text == "<" {
                            generic_depth += 1;
                        } else if text == ">" {
                            generic_depth = generic_depth.saturating_sub(1);
                            if generic_depth == 0 {
                                stage = 1;
                            }
                        }
                        self.frames[idx].phase = Phase::HandleTypeAlias {
                            stage,
                            brace_count,
                            generic_depth,
                            name,
                        };
                    }
                    4 => {
                        if matches!(text, "{" | "${") {
                            brace_count += 1;
                        } else if text == "}" {
                            brace_count = brace_count.saturating_sub(1);
                            if brace_count == 0 {
                                ctx.abandon_declaration_begun(false);
                                self.frames[idx].phase = Phase::Global;
                                return false;
                            }
                        }
                        self.frames[idx].phase = Phase::HandleTypeAlias {
                            stage,
                            brace_count,
                            generic_depth,
                            name,
                        };
                    }
                    _ => {
                        self.frames[idx].phase = Phase::Global;
                    }
                }
                false
            }
            Phase::SkipInterface {
                mut brace_count,
                mut started,
            } => {
                let text = tok.text.as_str();
                if matches!(text, "{" | "${") {
                    started = started || text == "{";
                    brace_count += 1;
                } else if text == "}" && brace_count > 0 {
                    brace_count -= 1;
                    if brace_count == 0 && started {
                        ctx.abandon_declaration_begun(false);
                        self.frames[idx].phase = Phase::Global;
                        return false;
                    }
                }
                self.frames[idx].phase = Phase::SkipInterface {
                    brace_count,
                    started,
                };
                false
            }
            Phase::ConsumeGenericTypeParams {
                mut depth,
                mut braces,
                resume,
            } => {
                let text = tok.text.as_str();
                if matches!(text, "{" | "${") {
                    braces += 1;
                } else if text == "}" && braces > 0 {
                    braces -= 1;
                } else if matches!(text, "}" | ";") && braces == 0 {
                    self.frames[idx].phase = match resume {
                        GenericResume::Global => Phase::Global,
                        GenericResume::Function => Phase::Function,
                    };
                    let _ = self.step_at(idx, tok, ctx, true);
                    return false;
                }
                if text == "<" {
                    depth += 1;
                } else if text == ">" {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        self.frames[idx].phase = match resume {
                            GenericResume::Global => Phase::Global,
                            GenericResume::Function => Phase::Function,
                        };
                        return false;
                    }
                }
                self.frames[idx].phase = Phase::ConsumeGenericTypeParams {
                    depth,
                    braces,
                    resume,
                };
                false
            }
            Phase::ReadNamespaceName => {
                let text = tok.text.as_str();
                let first = text.chars().next();
                if matches!(text, "in" | "instanceof")
                    || (ctx.newline && self.frames[idx].last_text() != Some("."))
                    || first.is_some_and(|c| {
                        c.is_ascii() && !(c.is_alphabetic() || matches!(c, '_' | '$' | '\\'))
                    })
                {
                    self.frames[idx].phase = Phase::Global;
                    let _ = self.step_at(idx, tok, ctx, true);
                } else {
                    self.frames[idx].phase = Phase::ReadNamespaceBody { name: tok.clone() };
                }
                false
            }
            Phase::ReadNamespaceBody { name } => {
                let text = tok.text.as_str();
                if text == "{" {
                    self.frames[idx].phase = Phase::Global;
                    self.read_object(idx, ctx, true);
                    self.frames[idx].last_tokens = text.to_owned();
                    self.frames[idx].prev_token = text.to_owned();
                } else if text == "." {
                    self.frames[idx].phase = Phase::ReadNamespaceName;
                } else {
                    self.frames[idx].phase = Phase::Global;
                    let _ = self.step_at(idx, &name, ctx, true);
                    let _ = self.step_at(idx, tok, ctx, true);
                }
                false
            }
            Phase::CollectComputedName {
                mut tokens,
                mut depth,
            } => {
                let text = tok.text.as_str();
                if text == "[" {
                    depth += 1;
                } else if text == "]" {
                    depth -= 1;
                }
                if depth < 0 {
                    let joined: String = tokens.join("");
                    let cleaned = joined
                        .replace('\'', "")
                        .replace('"', "")
                        .replace('+', "")
                        .replace(' ', "");
                    self.frames[idx].last_tokens = to_camel_case(&cleaned);
                    self.frames[idx].phase = Phase::Global;
                } else {
                    tokens.push(text.to_owned());
                    self.frames[idx].phase = Phase::CollectComputedName { tokens, depth };
                }
                false
            }
            Phase::SubState | Phase::TypeAnnotation(_) => unreachable!(),
        }
    }

    fn push_sub_state(
        &mut self,
        parent_idx: usize,
        child: TsFrame,
        action: ReturnAction,
    ) -> usize {
        let saved = std::mem::replace(&mut self.frames[parent_idx].phase, Phase::SubState);
        self.frames[parent_idx].saved_phase = Box::new(saved);
        self.frames[parent_idx].return_action = action;
        self.frames.push(child);
        self.frames.len() - 1
    }

    fn on_child_return(
        &mut self,
        parent_idx: usize,
        child: TsFrame,
        ctx: &mut AnalysisContext,
    ) {
        self.frames[parent_idx].last_group_empty = child.empty_parenthesis;
        self.frames[parent_idx].last_group_typed_params = child.typed_parameters;
        let action = std::mem::replace(
            &mut self.frames[parent_idx].return_action,
            ReturnAction::None,
        );
        match action {
            ReturnAction::None => {}
            ReturnAction::BindingCandidate {
                kind,
                start_complexity,
                track_complexity,
                class_expression,
            } => {
                let (defaults, full_parameters) = child
                    .binding_candidate
                    .map(|bc| (bc.defaults, bc.parameters.unwrap_or_default()))
                    .unwrap_or((0, Vec::new()));
                let summary = BindingSummary {
                    defaults,
                    expression_complexity: if track_complexity {
                        ctx.current_function.cyclomatic_complexity - start_complexity
                    } else {
                        0
                    },
                    confirmed_defaults: if track_complexity {
                        child.confirmed_binding_defaults
                    } else {
                        0
                    },
                    full_parameters,
                };
                match kind {
                    CandidateKind::Pending => {
                        self.frames[parent_idx].pending_bindings = Some(summary);
                    }
                    CandidateKind::Catch => {
                        ctx.add_condition(summary.defaults);
                        self.frames[parent_idx].phase = Phase::ExpectingStatementOrBlock;
                    }
                    CandidateKind::GroupedObjectMethod => {
                        if let Some(pb) = self.frames[parent_idx].parameter_bindings.as_mut() {
                            pb.read_token("}", false, None);
                        }
                    }
                    CandidateKind::Object => {
                        if class_expression {
                            self.signals.closed_class_expression = true;
                        }
                        self.frames[parent_idx].pending_bindings = Some(summary);
                        self.frames[parent_idx].phase = Phase::Global;
                    }
                }
            }
            ReturnAction::EndFunctionBody => {
                self.next_closed_id += 1;
                self.signals.last_closed_function_body_id = self.next_closed_id;
                self.signals.last_closed_function_body_braceless =
                    self.frames[parent_idx].current_fn_braceless;
                self.pop_function_from_stack(parent_idx, ctx);
            }
            ReturnAction::ConditionCallback => {
                self.frames[parent_idx].phase = Phase::ExpectingStatementOrBlock;
            }
            ReturnAction::StatementBlockCallback => {
                self.frames[parent_idx].prev_token.clear();
                self.frames[parent_idx].phase = Phase::Global;
            }
        }
    }

    fn alloc_frame(&mut self) -> TsFrame {
        let id = self.next_frame_id;
        self.next_frame_id += 1;
        TsFrame::new(id)
    }

    // ---- Binding & function lifecycle ----

    fn resolve_pending_bindings(
        &mut self,
        idx: usize,
        token: &str,
        ctx: &mut AnalysisContext,
    ) {
        let Some(pending) = self.frames[idx].pending_bindings.take() else {
            return;
        };
        if matches!(token, "=" | "of" | "in") {
            if self.frames[idx].binding_candidate.is_some() {
                self.frames[idx].confirmed_binding_defaults += pending.defaults;
            } else {
                ctx.add_condition(pending.defaults);
            }
        } else if matches!(token, "=>" | ":") {
            self.frames[idx].pending_bindings = Some(pending);
        } else {
            ctx.add_condition(pending.confirmed_defaults);
        }
    }

    fn read_binding_candidate(
        &mut self,
        idx: usize,
        closing: &'static str,
        kind: CandidateKind,
        as_object: bool,
        track_complexity: bool,
        class_expression: bool,
        ctx: &AnalysisContext,
    ) -> usize {
        let mut candidate = self.alloc_frame();
        candidate.as_object = as_object;
        candidate.binding_candidate = Some(JavaScriptBindings::for_candidate(
            closing,
            closing == ")",
        ));
        let start_complexity = ctx.current_function.cyclomatic_complexity;
        self.push_sub_state(
            idx,
            candidate,
            ReturnAction::BindingCandidate {
                kind,
                start_complexity,
                track_complexity,
                class_expression,
            },
        )
    }

    fn read_parenthesis_group(&mut self, idx: usize, ctx: &AnalysisContext) {
        let prev = if self.frames[idx].prev_token.is_empty() {
            None
        } else {
            Some(self.frames[idx].prev_token.as_str())
        };
        if parameter_group(prev, self.frames[idx].prev_token_type_arg_end) {
            self.read_binding_candidate(
                idx,
                ")",
                CandidateKind::Pending,
                false,
                true,
                false,
                ctx,
            );
        } else {
            let mut group = self.alloc_frame();
            group.call_group = true;
            self.push_sub_state(idx, group, ReturnAction::None);
        }
        self.frames[idx].has_parenthesis_group = true;
    }

    fn push_function_to_stack(&mut self, idx: usize, ctx: &mut AnalysisContext) {
        if self.frames[idx].in_abstract_context {
            return;
        }
        self.frames[idx].started_function = true;
        self.frames[idx].current_fn_async_body = false;
        self.frames[idx].current_fn_braceless = false;
        self.frames[idx].current_fn_optimistic = false;
        let name = if self.frames[idx].function_name.is_empty() {
            "(anonymous)".to_owned()
        } else {
            self.frames[idx].function_name.clone()
        };
        ctx.push_new_function(&name);
        self.async_body_stack.push(false);
    }

    fn pop_function_from_stack(&mut self, idx: usize, ctx: &mut AnalysisContext) {
        if self.frames[idx].started_function {
            let defined_in_fn = ctx.current_function.defined_in_function;
            let fn_end_line = ctx.current_function.end_line;
            // For an expression-bodied arrow ended by a closing delimiter (')', ',', ';', '}'),
            // Python pops the arrow before nd/ns/cognitive see that delimiter so the delimiter
            // closes the enclosing group (e.g. `users.map(u => u.id)`).
            let moved_closer = if self.frames[idx].expression_body && ctx.record_tokens {
                ctx.current_function.tokens.last().and_then(|t| {
                    matches!(t.text.as_str(), ")" | "]" | "," | ";").then(|| ())
                }).and_then(|_| ctx.current_function.tokens.pop())
            } else {
                None
            };
            ctx.end_of_function();
            if let Some(closer) = moved_closer {
                ctx.current_function.tokens.push(closer);
            }
            if self.async_body_stack.len() > 1 {
                self.async_body_stack.pop();
            }
            if (defined_in_fn || ctx.current_function.name == "(component)")
                && fn_end_line > ctx.current_function.end_line
            {
                ctx.current_function.end_line = fn_end_line;
            }
        }
        if self.frames[idx].expression_body {
            self.close_expression_body(idx);
        }
        self.frames[idx].started_function = false;
        self.frames[idx].in_prop_value = false;
        self.frames[idx].current_fn_braceless = false;
        self.frames[idx].current_fn_optimistic = false;
    }

    fn close_expression_body(&mut self, idx: usize) {
        self.frames[idx].expression_body = false;
        let id = self.frames[idx].id;
        if let Some(pos) = self.expression_arrows.iter().rposition(|&x| x == id) {
            self.expression_arrows.remove(pos);
        }
    }

    fn push_arrow_function(&mut self, idx: usize, ctx: &mut AnalysisContext) {
        let pending = self.frames[idx].pending_bindings.take();
        if self.frames[idx].started_function {
            return;
        }
        if let Some(p) = &pending {
            ctx.add_condition(-p.expression_complexity);
        }
        self.push_function_to_stack(idx, ctx);
        if let Some(p) = pending {
            ctx.current_function.full_parameters = p.full_parameters;
            ctx.add_condition(p.defaults + p.expression_complexity);
        }
    }

    fn end_statement(&mut self, idx: usize, ctx: &mut AnalysisContext) {
        self.frames[idx].function_name.clear();
        self.pop_function_from_stack(idx, ctx);
        self.frames[idx].static_seen = false;
        self.frames[idx].async_seen = false;
        self.frames[idx].in_abstract_context = false;
        self.frames[idx].in_prop_value = false;
        self.frames[idx].prev_token.clear();
        self.frames[idx].prev_token_is_conditional_colon = false;
        if self.frames[idx].last_text() != Some(",") {
            self.frames[idx].declaration_binding = None;
        }
    }

    fn statemachine_return(&mut self, idx: usize, ctx: &mut AnalysisContext) {
        self.frames[idx].to_exit = true;
        self.statemachine_before_return(idx, ctx);
    }

    fn statemachine_before_return(&mut self, idx: usize, ctx: &mut AnalysisContext) {
        if self.frames[idx].started_function {
            let discard = match &self.frames[idx].phase {
                Phase::TypeAnnotation(ann)
                    if ann.discard_signature
                        && !matches!(
                            ann.saved_token.as_ref().map(|t| t.text.as_str()),
                            Some("{" | "=>")
                        ) =>
                {
                    Some(ann.forgiven)
                }
                _ => None,
            };
            if let Some(forgiven) = discard {
                self.discard_typed_signature(idx, forgiven, ctx);
            } else {
                self.pop_function_from_stack(idx, ctx);
            }
        }
    }

    fn discard_signature(&mut self, idx: usize, ctx: &mut AnalysisContext) {
        if self.frames[idx].expression_body {
            if let Some((long_name, full_params)) = self.frames[idx].arrow_signature.take() {
                ctx.current_function.long_name = long_name;
                ctx.current_function.full_parameters = full_params;
            }
            let defaults = self.frames[idx]
                .parameter_bindings
                .as_ref()
                .map_or(0, |b| b.defaults);
            ctx.add_condition(-defaults);
        } else if self.frames[idx].started_function {
            self.abandon_function(idx, ctx);
        }
        self.frames[idx].phase = Phase::Global;
    }

    fn abandon_function(&mut self, idx: usize, ctx: &mut AnalysisContext) {
        let mut expression = ctx.current_function.clone();
        let was_optimistic = self.frames[idx].current_fn_optimistic;
        ctx.forgive = true;
        ctx.end_of_function();
        if self.async_body_stack.len() > 1 {
            self.async_body_stack.pop();
        }
        self.frames[idx].started_function = false;
        self.frames[idx].current_fn_optimistic = false;
        let defaults = self.frames[idx]
            .parameter_bindings
            .as_ref()
            .map_or(0, |b| b.defaults);
        ctx.add_condition(expression.cyclomatic_complexity - 1 - defaults);
        ctx.current_function.token_count += expression.token_count - 1;
        ctx.current_function.nloc += expression.nloc - 1;
        if ctx.record_tokens
            && (was_optimistic || self.frames[idx].in_prop_value || !self.class_field_annotations)
        {
            // Preserve tokens of abandoned expressions/calls in the enclosing function,
            // while excluding bodyless TypeScript overload signatures.
            ctx.current_function.tokens.append(&mut expression.tokens);
        }
        if self.frames[idx].expression_body {
            self.close_expression_body(idx);
        }
    }

    fn discard_typed_signature(
        &mut self,
        idx: usize,
        forgiven: bool,
        ctx: &mut AnalysisContext,
    ) {
        let defined_in_fn = ctx.current_function.defined_in_function;
        ctx.abandon_declaration();
        if forgiven && !defined_in_fn {
            ctx.forgive = false;
        }
        let dropped = ctx.current_function.clone();
        if let Some(enclosing) = ctx.stacked_functions.pop() {
            ctx.current_function = enclosing;
            ctx.current_function.nloc += dropped.nloc - 1;
            ctx.current_function.token_count += dropped.token_count - 1;
        }
        if self.async_body_stack.len() > 1 {
            self.async_body_stack.pop();
        }
        self.frames[idx].started_function = false;
        self.frames[idx].in_prop_value = false;
    }

    fn abandon_optimistic_parameter_group(&mut self, idx: usize, ctx: &mut AnalysisContext) {
        self.abandon_function(idx, ctx);
        self.frames[idx].open_groups += 1;
    }

    fn end_grouped_function_expression(&mut self, idx: usize, ctx: &mut AnalysisContext) {
        self.frames[idx].open_groups = self.frames[idx].open_groups.saturating_sub(1);
        self.pop_function_from_stack(idx, ctx);
    }

    // ---- Core state handlers ----

    fn state_global(&mut self, idx: usize, tok: &JsToken, ctx: &mut AnalysisContext) {
        let text = tok.text.as_str();
        if self.frames[idx].pending_bindings.is_some() {
            self.resolve_pending_bindings(idx, text, ctx);
        }
        if self.frames[idx].async_seen {
            if tok.flags.arrow_type_param {
                return;
            }
            if !matches!(text, "(" | "=>") && !text.starts_with('<') {
                self.frames[idx].async_named_prefix = self.frames[idx].last_text() == Some("async")
                    && !ctx.newline
                    && is_python_identifier_or_dollar(text);
            }
        }

        if self.frames[idx].ts_declare || is_declaration_word(text) || is_marker_token(text) {
            if (self.frames[idx].ts_declare || is_declaration_word(text))
                && self.handle_type_declaration(idx, tok, ctx)
            {
                return;
            }

            if is_marker_token(text) {
                if tok.flags.return_type_colon {
                    self.consume_type_annotation(idx, false, false, false, true);
                    return;
                }
                if text == "new" && tok.flags.member_name {
                    if self.frames[idx].in_prop_value {
                        self.end_statement(idx, ctx);
                    }
                    self.frames[idx].last_tokens = text.to_owned();
                    self.frames[idx].prev_token.clear();
                    return;
                }
                if text == "static" {
                    if self.frames[idx].in_prop_value {
                        self.end_field_before_modifier(idx, ctx);
                    }
                    self.frames[idx].static_seen = true;
                    self.frames[idx].prev_token = text.to_owned();
                    return;
                }
                if text == "async" {
                    if !self.frames[idx].async_seen {
                        self.frames[idx].async_named_prefix = false;
                    }
                    if self.frames[idx].as_class {
                        if self.frames[idx].in_prop_value {
                            self.end_field_before_modifier(idx, ctx);
                            self.frames[idx].class_async_modifier = !self.frames[idx].in_prop_value;
                        } else {
                            self.frames[idx].class_async_modifier =
                                self.frames[idx].starts_class_member(ctx.newline);
                        }
                    }
                    self.frames[idx].async_seen = true;
                    self.frames[idx].async_function_operand = self.frames[idx]
                        .starts_function_operand(self.class_field_annotations, ctx.newline);
                    self.frames[idx].prev_token = text.to_owned();
                    return;
                }
                if text == "new" {
                    if !self.frames[idx].as_class
                        || !self.read_class_new(idx, tok, false, ctx)
                    {
                        self.frames[idx].prev_token = text.to_owned();
                    }
                    return;
                }
                if text == "?" && self.frames[idx].as_class {
                    if self.optional_class_member(idx, tok, ctx) {
                        return;
                    }
                }
                if text != ":" {
                    if text == "?" || !self.frames[idx].as_object {
                        self.frames[idx].ternary_depth += 1;
                        if text == "case" {
                            self.frames[idx].case_colon_depth = self.frames[idx].ternary_depth;
                        }
                    }
                } else if self.frames[idx].ternary_depth > 0
                    || (self.frames[idx].last_tokens == "default" && !self.frames[idx].as_object)
                {
                    let mut is_cond_colon = false;
                    if self.frames[idx].last_tokens != "default" {
                        if self.frames[idx].expression_body
                            && self.frames[idx].ternary_depth
                                == self.frames[idx].expression_ternary_depth
                        {
                            self.pop_function_from_stack(idx, ctx);
                        }
                        if self.frames[idx].ternary_depth == self.frames[idx].case_colon_depth {
                            self.frames[idx].case_colon_depth = 0;
                        } else {
                            is_cond_colon = true;
                        }
                        self.frames[idx].ternary_depth -= 1;
                    }
                    self.frames[idx].last_tokens = text.to_owned();
                    self.frames[idx].prev_token = text.to_owned();
                    self.frames[idx].prev_token_is_conditional_colon = is_cond_colon;
                    return;
                }
            }
        }

        if text == "<" {
            self.frames[idx].generic_prefix = self.frames[idx].prev_token.clone();
            if tok.flags.arrow_type_param {
                self.frames[idx].prev_token = ">".to_owned();
                self.consume_generic_type_params(idx, GenericResume::Global);
                return;
            }
        }

        if self.frames[idx].as_object && self.handle_object_member(idx, tok, ctx) {
            return;
        }

        if matches!(text, "." | "?.") {
            self.frames[idx].phase = Phase::Field;
            self.frames[idx].last_tokens.push_str(text);
            if self.frames[idx].prev_token != "new" || !self.class_field_annotations {
                self.frames[idx].prev_token = ".".to_owned();
            }
            return;
        }

        if text == "function" && !tok.flags.member_name {
            self.frames[idx].function_operand = self.frames[idx]
                .starts_function_operand(self.class_field_annotations, ctx.newline);
            if self.frames[idx].started_function && !self.frames[idx].as_object {
                self.pop_function_from_stack(idx, ctx);
            }
            self.frames[idx].signature = true;
            self.frames[idx].arrow_only_signature = false;
            self.frames[idx].phase = Phase::Function;
            self.frames[idx].async_signature = self.frames[idx].last_text() == Some("async")
                && self.frames[idx].prev_token == "async"
                && !ctx.newline;
        } else if matches!(text, "if" | "switch" | "for" | "while" | "catch")
            && !tok.flags.member_name
        {
            self.frames[idx].condition_kind = Some(text.to_owned());
            self.frames[idx].phase = Phase::ExpectingConditionAndStatementBlock;
        } else if matches!(text, "else" | "do" | "try" | "final") {
            self.frames[idx].phase = Phase::ExpectingStatementOrBlock;
        } else if text == "=>" {
            if self.frames[idx].prev_token != "(" {
                self.frames[idx].async_signature =
                    self.frames[idx].async_seen && self.frames[idx].async_named_prefix;
            }
            self.frames[idx].arrow_line = Some(ctx.current_line);
            if self.frames[idx].pending_bindings.is_none() {
                let name = if self.frames[idx].async_seen
                    && self.frames[idx].last_text() == Some("async")
                {
                    "async".to_owned()
                } else {
                    self.frames[idx].last_tokens.clone()
                };
                if is_python_identifier_or_dollar(&name) {
                    self.frames[idx].pending_bindings = Some(BindingSummary {
                        defaults: 0,
                        expression_complexity: 0,
                        confirmed_defaults: 0,
                        full_parameters: vec![name],
                    });
                }
            }
            self.frames[idx].phase = Phase::ArrowFunction;
        } else if text == "=" {
            if self.frames[idx].declaration_binding.is_some() {
                self.frames[idx].declaration_binding = Some(false);
            }
            let name = self.frames[idx].last_tokens.clone();
            if name
                .chars()
                .next()
                .is_some_and(|c| c.is_alphabetic() || matches!(c, '_' | '$' | '#'))
            {
                self.frames[idx].function_name = name;
                self.frames[idx].function_name_is_member = self.frames[idx]
                    .last_token
                    .as_ref()
                    .is_some_and(|t| t.flags.member_name);
            }
        } else if text == "<"
            && (self.frames[idx].class_body_pending > 0 || tok.flags.constructor_type_open)
        {
            self.consume_generic_type_params(idx, GenericResume::Global);
        } else if text == "(" {
            self.frames[idx].async_signature = self.frames[idx].prev_token == "async"
                && self.frames[idx].async_arrow_prefix(ctx.newline);
            self.frames[idx].parenthesis_prefix = self.frames[idx].prev_token.clone();
            self.frames[idx].parenthesis_prefix_type_arg_end =
                self.frames[idx].prev_token_type_arg_end;
            self.frames[idx].has_parenthesis_group = false;

            if tok.flags.arrow_param_open {
                self.frames[idx].signature = true;
                self.frames[idx].arrow_only_signature = true;
                self.frames[idx].phase = Phase::Function;
                let _ = self.step_at(idx, tok, ctx, true);
            } else if matches!(self.frames[idx].prev_token.as_str(), "." | "new")
                || self.frames[idx]
                    .binding_candidate
                    .as_ref()
                    .is_some_and(|b| b.in_expression())
            {
                self.read_parenthesis_group(idx, ctx);
            } else if !self.frames[idx].function_name.is_empty()
                && (self.frames[idx].last_tokens == self.frames[idx].function_name
                    || matches!(self.frames[idx].prev_token.as_str(), "=" | "async")
                    || (self.frames[idx].prev_token == ">"
                        && matches!(self.frames[idx].generic_prefix.as_str(), "=" | "async")))
            {
                self.frames[idx].signature = self.frames[idx].last_text() != Some("=");
                self.frames[idx].arrow_only_signature = true;
                if !self.frames[idx].started_function {
                    let fname = self.frames[idx].function_name.clone();
                    let fn_tok = JsToken {
                        text: fname,
                        kind: crate::token::TokenKind::Code,
                        flags: super::expression::JsTokenFlags {
                            member_name: self.frames[idx].function_name_is_member,
                            ..Default::default()
                        },
                        raw_optional: false,
                        ignored_condition: false,
                        space_before: false,
                        interpolation_tokens: Vec::new(),
                    };
                    self.state_function(idx, &fn_tok, ctx);
                }
                self.frames[idx].phase = Phase::Function;
                let _ = self.step_at(idx, tok, ctx, true);
            } else {
                self.frames[idx].function_name.clear();
                self.read_parenthesis_group(idx, ctx);
            }
        } else if text == "[" && !matches!(self.frames[idx].prev_token.as_str(), "." | ")" | "]" | "}")
        {
            let prev = self.frames[idx].prev_token.as_str();
            let operand = prev
                .chars()
                .next()
                .is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '$' | '#' | '\'' | '"' | '`'));
            if !operand
                || matches!(
                    prev,
                    "const" | "let" | "var" | "return" | "throw" | "yield" | "await"
                )
            {
                self.read_binding_candidate(
                    idx,
                    "]",
                    CandidateKind::Pending,
                    false,
                    true,
                    false,
                    ctx,
                );
            }
        } else if tok.flags.jsx_child_brace {
            let mut group = self.alloc_frame();
            group.call_group = true;
            self.push_sub_state(idx, group, ReturnAction::None);
        } else if text == "{" {
            if self.frames[idx].started_function && !self.frames[idx].expression_body {
                let async_sig = self.frames[idx].async_signature;
                self.frames[idx].current_fn_async_body = async_sig;
                if let Some(top) = self.async_body_stack.last_mut() {
                    *top = async_sig;
                }
                let mut child = self.alloc_frame();
                if self.frames[idx].function_operand {
                    child.function_operand_body = true;
                    self.frames[idx].function_operand = false;
                }
                self.push_sub_state(idx, child, ReturnAction::EndFunctionBody);
            } else if self.frames[idx].statement_block_start() {
                self.state_expecting_statement_or_block(idx, tok, ctx);
            } else {
                self.read_object(idx, ctx, false);
            }
        } else if text == ")" && self.frames[idx].open_groups > 0 {
            self.end_grouped_function_expression(idx, ctx);
        } else if matches!(text, "}" | ")")
            || (text == "]"
                && self.frames[idx]
                    .binding_candidate
                    .as_ref()
                    .is_some_and(|b| b.is_empty()))
        {
            self.frames[idx].empty_parenthesis = self.frames[idx].last_token.is_none();
            if text == "}" && self.frames[idx].function_operand_body {
                self.next_closed_id += 1;
                self.signals.last_closed_function_operand_id = self.next_closed_id;
            }
            self.statemachine_return(idx, ctx);
        } else if text == ";"
            || (text == ","
                && self.frames[idx].expression_body
                && (self.frames[idx].as_object
                    || self.frames[idx].binding_candidate.is_some()
                    || self.frames[idx].call_group))
            || (ctx.newline
                && (!self.frames[idx].as_object
                    || self.frames[idx].as_class
                    || !self.frames[idx].in_prop_value
                    || self.frames[idx].started_function)
                && (text != "?" || !(self.frames[idx].as_class && self.frames[idx].in_prop_value))
                && (!self.frames[idx].expression_body
                    || self.frames[idx].last_text() == Some(",")))
        {
            self.end_statement(idx, ctx);
        }

        // Tail tokens
        if text == "`" {
            self.frames[idx].phase = Phase::TemplateLiteral;
        } else if text == ":" && !self.frames[idx].as_object {
            self.read_runtime_colon(idx);
            return;
        } else if text == "!" {
            self.frames[idx].postfix_operand = self.frames[idx].assertion_operand(ctx.newline);
        } else if text == "/" {
            let line = ctx.current_line;
            self.frames[idx].slash_can_close_literal = self.frames[idx].possible_regex_line == Some(line);
            if self.frames[idx].prev_token.is_empty()
                || matches!(self.frames[idx].last_text(), Some("}" | "return" | "throw"))
                || !ends_expression(
                    self.frames[idx].last_text().unwrap_or(""),
                    self.frames[idx].last_type_arg_end(),
                )
            {
                self.frames[idx].possible_regex_line = Some(line);
            }
        } else if text == "," {
            if self.frames[idx].declaration_binding.is_some() {
                self.frames[idx].declaration_binding = Some(true);
            }
            if self.frames[idx].as_object {
                self.frames[idx].in_prop_value = false;
                self.frames[idx].default_value = false;
            }
        }

        self.frames[idx].last_tokens = text.to_owned();
        if self.frames[idx].prev_token != "new" {
            self.frames[idx].prev_token = text.to_owned();
            self.frames[idx].prev_token_is_conditional_colon = false;
            self.frames[idx].prev_token_type_arg_end = tok.flags.type_arg_end;
        }
    }

    fn state_arrow_function(&mut self, idx: usize, tok: &JsToken, ctx: &mut AnalysisContext) {
        self.push_arrow_function(idx, ctx);
        if let Some(arrow_line) = self.frames[idx].arrow_line {
            if self.frames[idx].started_function {
                ctx.current_function.start_line = arrow_line;
            }
        }
        if self.frames[idx].started_function && tok.text != "{" {
            let async_sig = self.frames[idx].async_signature;
            self.frames[idx].current_fn_async_body = async_sig;
            if let Some(top) = self.async_body_stack.last_mut() {
                *top = async_sig;
            }
        }
        if tok.text == "{" {
            if self.frames[idx].expression_body {
                self.close_expression_body(idx);
            }
        } else if self.frames[idx].started_function && !self.frames[idx].expression_body {
            self.frames[idx].expression_body = true;
            self.frames[idx].expression_ternary_depth = self.frames[idx].ternary_depth;
            self.expression_arrows.push(self.frames[idx].id);
        }
        self.frames[idx].function_name.clear();
        self.frames[idx].async_seen = false;
        self.frames[idx].static_seen = false;
        self.frames[idx].phase = Phase::Global;
        let _ = self.step_at(idx, tok, ctx, true);
    }

    fn state_function(&mut self, idx: usize, tok: &JsToken, ctx: &mut AnalysisContext) {
        let text = tok.text.as_str();
        if text == "*" {
            return;
        }
        if text == "<" {
            self.consume_generic_type_params(idx, GenericResume::Function);
            return;
        }
        if text.starts_with('<') && text.ends_with('>') && text.len() > 1 {
            return;
        }
        if text != "(" {
            if text
                .chars()
                .next()
                .is_some_and(|c| c.is_alphabetic() || matches!(c, '_' | '$' | '#'))
            {
                self.frames[idx].function_name = text.to_owned();
                self.frames[idx].function_name_is_member = tok.flags.member_name;
            } else {
                self.frames[idx].function_name.clear();
                self.frames[idx].function_name_is_member = false;
            }
            self.frames[idx].static_seen = false;
            self.frames[idx].async_seen = false;
        } else {
            if self.frames[idx].expression_body {
                self.frames[idx].arrow_signature = Some((
                    ctx.current_function.long_name.clone(),
                    ctx.current_function.full_parameters.clone(),
                ));
            }
            if !self.frames[idx].started_function {
                self.push_function_to_stack(idx, ctx);
                if self.frames[idx].started_function && ctx.record_tokens {
                    if let Some(enclosing) = ctx.stacked_functions.last_mut() {
                        if enclosing.tokens.last().is_some_and(|t| t.text == "(") {
                            if let Some(open_paren) = enclosing.tokens.pop() {
                                ctx.current_function.tokens.push(open_paren);
                            }
                        }
                    }
                }
                if self.frames[idx].started_function && !self.frames[idx].signature {
                    self.frames[idx].current_fn_optimistic = true;
                }
            }
            if self.frames[idx].in_abstract_context
                && self.frames[idx].as_namespace_class
                && self.frames[idx].function_name_is_member
            {
                self.frames[idx].parameter_bindings =
                    Some(JavaScriptBindings::for_candidate(")", true));
            } else {
                self.frames[idx].parameter_bindings = Some(JavaScriptBindings::for_function(")"));
            }
            self.frames[idx].decorated_parameters = false;
            self.frames[idx].grouped_object_member = None;
            self.frames[idx].phase = Phase::Dec;
            ctx.add_to_long_name(&format!(" {text}"));
        }
    }

    fn state_dec(&mut self, idx: usize, tok: &JsToken, ctx: &mut AnalysisContext) {
        let text = tok.text.as_str();
        if tok.flags.arrow_type_param {
            ctx.add_to_long_name(&format!(" {text}"));
            return;
        }
        if matches!(text, "as" | "satisfies")
            && !self.frames[idx].signature
            && self.frames[idx].grouped_object_member.is_some()
            && self.frames[idx].last_text() == Some("}")
            && self.frames[idx]
                .parameter_bindings
                .as_ref()
                .is_some_and(|b| b.at_root())
            && self.class_field_annotations
            && self.frames[idx].assertion_operand(ctx.newline)
        {
            self.consume_type_annotation(idx, true, false, false, false);
            return;
        }
        if !self.frames[idx].signature
            && self.frames[idx]
                .parameter_bindings
                .as_ref()
                .is_some_and(|b| b.in_object_pattern())
        {
            if text == "(" && self.frames[idx].grouped_object_member.is_some() {
                self.read_grouped_object_method(idx, tok, ctx);
                return;
            }
            self.frames[idx].grouped_object_member = if matches!(
                self.frames[idx].last_text(),
                Some("{" | ",")
            ) && is_python_identifier_or_dollar(text)
            {
                Some(text.to_owned())
            } else {
                None
            };
        }
        if text == "("
            && self.frames[idx]
                .parameter_bindings
                .as_ref()
                .is_some_and(|b| b.at_start())
        {
            self.abandon_optimistic_parameter_group(idx, ctx);
            self.frames[idx].phase = Phase::Global;
            self.read_binding_candidate(
                idx,
                ")",
                CandidateKind::Pending,
                false,
                true,
                false,
                ctx,
            );
            return;
        }
        if text == "async"
            && !self.frames[idx].signature
            && self.frames[idx]
                .parameter_bindings
                .as_ref()
                .is_some_and(|b| b.at_start())
            && self.frames[idx].last_text() == Some("(")
        {
            self.frames[idx].phase = Phase::AfterPossibleAsyncParameter;
            self.ended_signatures.push(self.frames[idx].id);
            return;
        }
        if text == "@" {
            self.frames[idx].decorated_parameters = true;
        } else if self.frames[idx].expression_operand(text) {
            if let Some(name_tok) = self.frames[idx].last_token.clone() {
                self.abandon_optimistic_parameter_group(idx, ctx);
                self.frames[idx].phase = Phase::Global;
                let _ = self.step_at(idx, &name_tok, ctx, true);
                let _ = self.step_at(idx, tok, ctx, true);
                return;
            }
        }
        if text == "function"
            && self.frames[idx]
                .parameter_bindings
                .as_ref()
                .is_some_and(|b| b.defaults == 0)
            && !tok.flags.member_name
        {
            self.abandon_optimistic_parameter_group(idx, ctx);
            self.frames[idx].phase = Phase::Global;
            let _ = self.step_at(idx, tok, ctx, true);
            return;
        }
        if self.frames[idx]
            .parameter_bindings
            .as_ref()
            .is_some_and(|b| b.at_start())
            && self.frames[idx].last_text() == Some("(")
            && text.starts_with('<')
            && text.len() > 1
        {
            self.abandon_optimistic_parameter_group(idx, ctx);
            self.frames[idx].phase = Phase::Global;
            let _ = self.step_at(idx, tok, ctx, true);
            return;
        }

        let event = self.read_parameter_binding(idx, tok, ctx);
        if event.ended {
            if self.frames[idx].started_function && !self.frames[idx].expression_body {
                self.just_ended_formals = true;
            }
            self.frames[idx].phase = Phase::ExpectingFuncOpeningBracket;
            self.ended_signatures.push(self.frames[idx].id);
        } else if (!event.in_expression || event.root_separator) && text != "(" {
            return;
        }
        ctx.add_to_long_name(&format!(" {text}"));
    }

    fn read_parameter_binding(
        &mut self,
        idx: usize,
        tok: &JsToken,
        ctx: &mut AnalysisContext,
    ) -> super::bindings::BindingEvent {
        let event = self.frames[idx]
            .parameter_bindings
            .as_mut()
            .expect("parameter_bindings")
            .read_token(&tok.text, true, Some(&mut ctx.current_function));
        if event.initializer_started {
            ctx.add_condition(1);
            self.frames[idx].initializer_reader =
                Some(Box::new(TsMachine::new(self.class_field_annotations)));
        } else if event.in_expression {
            if event.initializer_ended {
                if let Some(mut init) = self.frames[idx].initializer_reader.take() {
                    init.finish(ctx);
                }
            } else if let Some(init) = self.frames[idx].initializer_reader.as_mut() {
                init.step(tok, ctx);
            }
        }
        event
    }

    fn state_after_possible_async_parameter(
        &mut self,
        idx: usize,
        tok: &JsToken,
        ctx: &mut AnalysisContext,
    ) {
        if follows_async_parameter(tok) {
            if tok.flags.optional {
                let already_skipped =
                    tok.flags.optional || tok.raw_optional || tok.flags.member_name || tok.ignored_condition;
                if !already_skipped {
                    ctx.add_condition(-1);
                }
            }
            let async_tok = JsToken {
                text: "async".to_owned(),
                kind: crate::token::TokenKind::Code,
                flags: Default::default(),
                raw_optional: false,
                ignored_condition: false,
                space_before: false,
                interpolation_tokens: Vec::new(),
            };
            self.read_parameter_binding(idx, &async_tok, ctx);
            self.frames[idx].phase = Phase::Dec;
            let _ = self.step_at(idx, tok, ctx, true);
        } else {
            self.begin_grouped_async_expression(idx, ctx);
            let _ = self.step_at(idx, tok, ctx, true);
        }
    }

    fn begin_grouped_async_expression(&mut self, idx: usize, ctx: &mut AnalysisContext) {
        self.abandon_optimistic_parameter_group(idx, ctx);
        let async_tok = JsToken {
            text: "async".to_owned(),
            kind: crate::token::TokenKind::Code,
            flags: Default::default(),
            raw_optional: false,
            ignored_condition: false,
            space_before: false,
            interpolation_tokens: Vec::new(),
        };
        self.frames[idx].phase = Phase::Global;
        let _ = self.step_at(idx, &async_tok, ctx, true);
    }

    fn read_grouped_object_method(&mut self, idx: usize, tok: &JsToken, ctx: &mut AnalysisContext) {
        let member = self.frames[idx].grouped_object_member.clone().unwrap_or_default();
        let child_idx = self.read_binding_candidate(
            idx,
            "}",
            CandidateKind::GroupedObjectMethod,
            true,
            false,
            false,
            ctx,
        );
        self.frames[child_idx].holds_members = true;
        self.frames[child_idx].last_tokens = member.clone();
        self.frames[child_idx].last_token = Some(JsToken {
            text: member,
            kind: crate::token::TokenKind::Code,
            flags: Default::default(),
            raw_optional: false,
            ignored_condition: false,
            space_before: false,
            interpolation_tokens: Vec::new(),
        });
        let _ = self.step_at(child_idx, tok, ctx, false);
    }

    fn state_expecting_func_opening_bracket(
        &mut self,
        idx: usize,
        tok: &JsToken,
        ctx: &mut AnalysisContext,
    ) {
        let text = tok.text.as_str();
        if text == ":"
            && self.frames[idx].as_namespace_class
            && self.frames[idx].function_name_is_member
        {
            self.consume_type_annotation(idx, false, false, false, true);
            return;
        }
        if text == ":" {
            if !self.frames[idx].as_class
                || !matches!(
                    self.frames[idx].function_name.as_str(),
                    "new" | "get new" | "set new"
                )
            {
                self.frames[idx].phase = Phase::Global;
            }
            let prop_arrow_ret = self.frames[idx].in_prop_value
                && !self.frames[idx].as_class
                && self.frames[idx].arrow_only_signature;
            self.consume_type_annotation(idx, false, false, prop_arrow_ret, true);
            return;
        } else if text == ";"
            && self.frames[idx].as_object
            && self.frames[idx].in_abstract_context
        {
            if self.frames[idx].started_function {
                self.pop_function_from_stack(idx, ctx);
            }
            self.frames[idx].in_abstract_context = false;
            self.frames[idx].phase = Phase::Global;
            return;
        } else if !matches!(text, "{" | "=>") {
            self.discard_signature(idx, ctx);
        }
        self.frames[idx].phase = Phase::Global;
        let _ = self.step_at(idx, tok, ctx, true);
    }

    fn state_field(&mut self, idx: usize, tok: &JsToken, ctx: &mut AnalysisContext) {
        if matches!(tok.text.as_str(), "(" | "[") {
            self.frames[idx].function_name.clear();
            self.frames[idx].prev_token = ".".to_owned();
            self.frames[idx].phase = Phase::Global;
            let _ = self.step_at(idx, tok, ctx, true);
            return;
        }
        self.frames[idx].last_tokens.push_str(&tok.text);
        self.frames[idx].phase = Phase::Global;
    }

    fn state_expecting_condition_and_statement_block(
        &mut self,
        idx: usize,
        tok: &JsToken,
        ctx: &mut AnalysisContext,
    ) {
        if tok.text == "await" {
            return;
        }
        if tok.text != "(" {
            self.frames[idx].phase = Phase::Global;
            let _ = self.step_at(idx, tok, ctx, true);
            return;
        }
        if self.frames[idx].condition_kind.as_deref() == Some("catch") {
            self.read_binding_candidate(
                idx,
                ")",
                CandidateKind::Catch,
                false,
                false,
                false,
                ctx,
            );
            return;
        }
        let mut condition = self.alloc_frame();
        condition.in_condition = true;
        self.push_sub_state(idx, condition, ReturnAction::ConditionCallback);
    }

    fn state_expecting_statement_or_block(
        &mut self,
        idx: usize,
        tok: &JsToken,
        ctx: &mut AnalysisContext,
    ) {
        if tok.text == "{" {
            let child = self.alloc_frame();
            self.push_sub_state(idx, child, ReturnAction::StatementBlockCallback);
        } else {
            self.frames[idx].prev_token.clear();
            self.frames[idx].phase = Phase::Global;
            let _ = self.step_at(idx, tok, ctx, true);
            if tok.text == "function" && matches!(self.frames[idx].phase, Phase::Function) {
                self.frames[idx].phase = Phase::BracelessFunctionDeclaration;
            }
        }
    }

    fn state_braceless_function_declaration(
        &mut self,
        idx: usize,
        tok: &JsToken,
        ctx: &mut AnalysisContext,
    ) {
        self.state_function(idx, tok, ctx);
        if tok.text == "(" && self.frames[idx].started_function {
            self.frames[idx].current_fn_braceless = true;
        }
    }

    // ---- Object & Class Members ----

    fn end_field_before_modifier(&mut self, idx: usize, ctx: &mut AnalysisContext) {
        if self.frames[idx].as_class
            && self.frames[idx].in_prop_value
            && self.frames[idx].ends_field_value(ctx.newline)
        {
            self.end_statement(idx, ctx);
        }
    }

    fn optional_class_member(
        &mut self,
        idx: usize,
        tok: &JsToken,
        ctx: &mut AnalysisContext,
    ) -> bool {
        if !self.frames[idx].typed_class_member(self.class_field_annotations) {
            return false;
        }
        let already_skipped =
            tok.flags.optional || tok.raw_optional || tok.flags.member_name || tok.ignored_condition;
        if !already_skipped {
            ctx.add_condition(-1);
        }
        true
    }

    fn read_class_new(
        &mut self,
        idx: usize,
        tok: &JsToken,
        after_field_type: bool,
        ctx: &mut AnalysisContext,
    ) -> bool {
        let previous = self.frames[idx].last_text().map(str::to_owned);
        if self.frames[idx].class_body_pending > 0 && previous.as_deref() == Some("extends") {
            return false;
        }
        if self.frames[idx].in_prop_value {
            if after_field_type {
                self.end_statement(idx, ctx);
            } else {
                self.end_field_before_modifier(idx, ctx);
            }
            if self.frames[idx].in_prop_value {
                return false;
            }
        } else if !(after_field_type || self.frames[idx].starts_class_member(ctx.newline)) {
            if !(previous.as_deref() == Some("*")
                && (self.frames[idx].class_generator_modifier
                    || self.frames[idx].static_seen
                    || (self.frames[idx].async_seen && self.frames[idx].class_async_modifier)))
            {
                return false;
            }
        }
        if self.frames[idx].started_function {
            if self.frames[idx].expression_body {
                self.pop_function_from_stack(idx, ctx);
            } else {
                self.discard_signature(idx, ctx);
            }
        }
        if !self.handle_object_member(idx, tok, ctx) {
            self.frames[idx].last_tokens = tok.text.clone();
        }
        self.frames[idx].prev_token.clear();
        true
    }

    fn handle_object_member(
        &mut self,
        idx: usize,
        tok: &JsToken,
        ctx: &mut AnalysisContext,
    ) -> bool {
        let text = tok.text.as_str();
        if (self.frames[idx].async_seen || self.frames[idx].static_seen)
            && matches!(text, ":" | "," | "}" | ";")
        {
            self.frames[idx].last_tokens = if self.frames[idx].async_seen {
                "async".to_owned()
            } else {
                "static".to_owned()
            };
            self.frames[idx].async_seen = false;
            self.frames[idx].static_seen = false;
        }
        if text == "=" {
            if self.frames[idx].as_class {
                self.frames[idx].in_prop_value = true;
            } else {
                self.frames[idx].default_value = true;
            }
        }
        if text == "*" && self.frames[idx].as_class {
            self.frames[idx].class_generator_modifier = !self.frames[idx].in_prop_value
                && matches!(self.frames[idx].last_text(), None | Some(";" | "}"));
        }
        if self.frames[idx].as_class
            && text.ends_with('?')
            && self.frames[idx].typed_class_member(self.class_field_annotations)
        {
            self.frames[idx].last_tokens = text[..text.len() - 1].to_owned();
            return true;
        }
        if text == "..." {
            self.frames[idx].in_prop_value = true;
            self.frames[idx].last_tokens = text.to_owned();
            return true;
        }
        if matches!(text, "get" | "set") {
            if self.frames[idx].in_prop_value {
                self.end_field_before_modifier(idx, ctx);
            }
            self.frames[idx].getter_setter_prefix = Some(text.to_owned());
            return true;
        }
        if let Some(prefix) = self.frames[idx].getter_setter_prefix.take() {
            if !matches!(text, "(" | ":" | "," | "}" | "=" | ";" | "<") {
                self.frames[idx].last_tokens = format!("{prefix} {text}");
                return true;
            }
            self.frames[idx].last_tokens = prefix;
        }
        if text == "[" {
            if self.frames[idx].in_prop_value {
                self.read_binding_candidate(
                    idx,
                    "]",
                    CandidateKind::Pending,
                    false,
                    true,
                    false,
                    ctx,
                );
            } else {
                self.frames[idx].phase = Phase::CollectComputedName {
                    tokens: Vec::new(),
                    depth: 0,
                };
            }
            return true;
        }
        if text == ":"
            && self.frames[idx].as_class
            && self.frames[idx].typed_class_member(self.class_field_annotations)
        {
            self.frames[idx].function_name = self.frames[idx].last_tokens.clone();
            self.frames[idx].annotating_class_field = true;
            self.consume_type_annotation(idx, false, false, false, false);
            if let Phase::TypeAnnotation(ann) = &mut self.frames[idx].phase {
                ann.class_field = true;
            }
            return true;
        }
        if text == ":" {
            let name = self.frames[idx].last_tokens.clone();
            let valid_quoted = self.frames[idx].last_text() == Some(name.as_str())
                && name.len() >= 2
                && ((name.starts_with('"') && name.ends_with('"'))
                    || (name.starts_with('\'') && name.ends_with('\'')));
            if valid_quoted
                || name
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_alphabetic() || matches!(c, '_' | '$' | '#'))
            {
                self.frames[idx].function_name = name;
            }
            self.frames[idx].in_prop_value = true;
            return true;
        } else if (text == "<" || (text.starts_with('<') && text.ends_with('>')))
            && (!self.frames[idx].in_prop_value
                || matches!(self.frames[idx].last_text(), Some(":" | "=")))
        {
            if text == "<" {
                self.consume_generic_type_params(idx, GenericResume::Global);
            }
            return true;
        } else if text == "(" {
            if matches!(self.frames[idx].prev_token.as_str(), "." | "new")
                || self.frames[idx].last_text() == Some(")")
            {
                self.read_parenthesis_group(idx, ctx);
                self.frames[idx].prev_token = text.to_owned();
                return true;
            }
            let confirmed_arrow = tok.flags.arrow_param_open;
            if self.frames[idx].in_prop_value
                && !confirmed_arrow
                && self.frames[idx].last_tokens != "="
                && ((self.frames[idx].as_class && self.frames[idx].last_text() != Some(":"))
                    || self.frames[idx].function_name.is_empty()
                    || self.frames[idx].last_tokens != self.frames[idx].function_name)
            {
                self.read_parenthesis_group(idx, ctx);
                self.frames[idx].prev_token = text.to_owned();
                return true;
            }
            self.frames[idx].async_signature = self.frames[idx].prev_token == "async"
                && (self.frames[idx].async_named_prefix
                    || (self.frames[idx].in_prop_value
                        && self.frames[idx].async_arrow_prefix(ctx.newline)));
            self.frames[idx].prev_token = text.to_owned();
            self.frames[idx].signature =
                !matches!(self.frames[idx].last_text(), Some("=" | ":"));
            self.frames[idx].arrow_only_signature = confirmed_arrow
                || !self.frames[idx].signature
                || (self.frames[idx].last_text() == Some("async")
                    && self.frames[idx].last_tokens == "="
                    && !self.frames[idx].holds_members);
            if !self.frames[idx].started_function {
                let name = if self.frames[idx].last_tokens == "="
                    && !self.frames[idx].function_name.is_empty()
                {
                    self.frames[idx].function_name.clone()
                } else {
                    self.frames[idx].last_tokens.clone()
                };
                let is_mem = self.frames[idx]
                    .last_token
                    .as_ref()
                    .is_some_and(|t| t.flags.member_name);
                let fn_tok = JsToken {
                    text: name,
                    kind: crate::token::TokenKind::Code,
                    flags: super::expression::JsTokenFlags {
                        member_name: is_mem,
                        ..Default::default()
                    },
                    raw_optional: false,
                    ignored_condition: false,
                    space_before: false,
                    interpolation_tokens: Vec::new(),
                };
                self.state_function(idx, &fn_tok, ctx);
            }
            self.frames[idx].phase = Phase::Function;
            let _ = self.step_at(idx, tok, ctx, true);
            return true;
        } else if text == "{" && self.frames[idx].static_seen && self.frames[idx].as_class {
            self.frames[idx].static_seen = false;
            let child = self.alloc_frame();
            self.push_sub_state(idx, child, ReturnAction::None);
            return true;
        } else if (self.frames[idx].async_seen || self.frames[idx].static_seen)
            && !matches!(text, "*" | "function" | "=>")
        {
            if text == "=" {
                self.frames[idx].static_seen = false;
                self.frames[idx].async_seen = false;
            } else {
                self.frames[idx].last_tokens = text.to_owned();
                return true;
            }
        }
        false
    }

    fn remember_class_role(&mut self, idx: usize, newline: bool) {
        let prev = self.frames[idx].prev_token.as_str();
        let is_expr = self.frames[idx].expression_body
            || is_class_expression_prefix(prev)
            || (matches!(prev, "return" | "throw" | "yield") && !newline);
        self.frames[idx].class_expression_roles.push(is_expr);
    }

    fn read_object(&mut self, idx: usize, ctx: &AnalysisContext, as_namespace: bool) {
        let class_expression = if !self.frames[idx].class_expression_roles.is_empty() {
            if self.frames[idx].class_body_pending > 0 {
                let popped = self.frames[idx].class_expression_roles.pop().unwrap_or(false);
                popped && self.frames[idx].class_expression_roles.is_empty()
            } else {
                self.frames[idx].class_expression_roles.clear();
                false
            }
        } else {
            false
        };
        let as_class = self.frames[idx].class_body_pending > 0;
        let holds_members = self.frames[idx].opens_members(ctx.newline, self.current_fn_async_body());
        if as_class {
            self.frames[idx].class_body_pending -= 1;
        }
        let static_seen = self.frames[idx].static_seen;
        let async_seen = self.frames[idx].async_seen;
        let parent_as_ns = self.frames[idx].as_namespace;
        self.frames[idx].static_seen = false;
        self.frames[idx].async_seen = false;

        let child_idx = self.read_binding_candidate(
            idx,
            "}",
            CandidateKind::Object,
            true,
            false,
            class_expression,
            ctx,
        );
        self.frames[child_idx].as_class = as_class;
        self.frames[child_idx].holds_members = holds_members;
        self.frames[child_idx].static_seen = static_seen;
        self.frames[child_idx].async_seen = async_seen;
        self.frames[child_idx].as_namespace = as_namespace;
        if as_class && parent_as_ns {
            self.frames[child_idx].as_namespace_class = true;
        }
    }

    // ---- TypeScript declarations ----

    fn handle_type_declaration(
        &mut self,
        idx: usize,
        tok: &JsToken,
        ctx: &mut AnalysisContext,
    ) -> bool {
        let text = tok.text.as_str();
        if matches!(text, "const" | "let" | "var") {
            self.frames[idx].declaration_binding = Some(true);
            self.frames[idx].last_tokens = text.to_owned();
            self.frames[idx].prev_token = text.to_owned();
            return true;
        } else if text == "class"
            && (!self.frames[idx].as_object || self.frames[idx].in_prop_value)
        {
            self.frames[idx].class_body_pending += 1;
        } else if matches!(text, "as" | "satisfies")
            && (!self.frames[idx].as_object || self.frames[idx].in_prop_value)
            && self.frames[idx].assertion_operand(ctx.newline)
        {
            self.consume_type_annotation(idx, false, true, false, false);
            return true;
        }
        if text == "declare" {
            self.frames[idx].ts_declare = true;
            return true;
        }
        if text == "class"
            && self.frames[idx].as_namespace
            && !(self.frames[idx].in_prop_value || self.frames[idx].ts_declare)
        {
            self.frames[idx].class_body_pending += 1;
        }
        if text == "namespace" {
            if !self.frames[idx].ts_declare {
                self.maybe_read_namespace(idx, ctx);
            }
            self.frames[idx].ts_declare = false;
            return false;
        }
        if text == "function" && self.frames[idx].ts_declare {
            self.frames[idx].ts_declare = false;
            ctx.abandon_declaration_begun(false);
            self.frames[idx].phase = Phase::SkipDeclaredFunction;
            return true;
        }
        self.frames[idx].ts_declare = false;

        if text == "type" && !self.frames[idx].as_object {
            self.frames[idx].pending_type_alias = self.frames[idx].expression_body;
            self.frames[idx].phase = Phase::HandleTypeAlias {
                stage: 0,
                brace_count: 0,
                generic_depth: 0,
                name: None,
            };
            return true;
        }

        if text == "interface" {
            self.frames[idx].phase = Phase::SkipInterface {
                brace_count: 0,
                started: false,
            };
            return true;
        }

        if text == "abstract" && self.frames[idx].as_object {
            self.frames[idx].in_abstract_context = true;
            ctx.abandon_declaration_begun(false);
            return true;
        }
        if text == "class" && self.frames[idx].class_body_pending > 0 {
            self.remember_class_role(idx, ctx.newline);
        }
        false
    }

    fn consume_generic_type_params(&mut self, idx: usize, resume: GenericResume) {
        self.frames[idx].phase = Phase::ConsumeGenericTypeParams {
            depth: 1,
            braces: 0,
            resume,
        };
    }

    fn consume_type_annotation(
        &mut self,
        idx: usize,
        chained_assertions: bool,
        runtime_assertion: bool,
        property_arrow_return: bool,
        return_annotation: bool,
    ) {
        let mut ann = TypeAnnotationState::new(
            chained_assertions,
            property_arrow_return,
            return_annotation,
            runtime_assertion,
        );
        if return_annotation
            && self.frames[idx].started_function
            && !self.frames[idx].arrow_only_signature
            && !self.frames[idx].expression_body
            && self.class_field_annotations
        {
            ann.discard_signature = true;
            ann.class_member = self.frames[idx].as_class;
        }
        if self.frames[idx].annotating_class_field
            || (self.frames[idx].as_class && self.frames[idx].in_prop_value && !return_annotation)
        {
            ann.class_member = true;
        }
        ann.abstract_member = self.frames[idx].in_abstract_context;

        let saved = std::mem::replace(
            &mut self.frames[idx].phase,
            Phase::TypeAnnotation(Box::new(ann)),
        );
        self.frames[idx].saved_phase = Box::new(saved);
    }

    fn maybe_read_namespace(&mut self, idx: usize, ctx: &AnalysisContext) {
        if !self.class_field_annotations
            || ctx.fileinfo.filename.to_ascii_lowercase().ends_with(".d.ts")
        {
            return;
        }
        if (self.frames[idx].as_object || self.frames[idx].binding_candidate.is_some())
            && !self.frames[idx].as_namespace
        {
            return;
        }
        if self.frames[idx].call_group
            || self.frames[idx].in_condition
            || self.frames[idx].open_groups > 0
        {
            return;
        }
        let prev = self.frames[idx].last_text();
        if matches!(prev, None | Some(";" | "}" | "export"))
            || (ctx.newline
                && prev.is_some_and(|p| ends_expression(p, self.frames[idx].last_type_arg_end())))
        {
            self.frames[idx].phase = Phase::ReadNamespaceName;
        }
    }

    fn read_runtime_colon(&mut self, idx: usize) {
        let is_param_type = self.frames[idx].declaration_binding == Some(true)
            || self.frames[idx].binding_candidate.as_ref().is_some_and(|b| {
                b.has_parameters_vec() && b.at_root() && !b.in_expression()
            });
        if is_param_type {
            self.frames[idx].typed_parameters = true;
            self.consume_type_annotation(idx, false, false, false, false);
        } else {
            self.frames[idx].phase = Phase::ExpectingStatementOrBlock;
        }
        self.frames[idx].prev_token = ":".to_owned();
    }
}

fn follows_async_parameter(tok: &JsToken) -> bool {
    matches!(tok.text.as_str(), ")" | "," | ":" | "=") || tok.flags.optional
}

fn to_camel_case(s: &str) -> String {
    let parts: Vec<&str> = s.split_whitespace().collect();
    if parts.is_empty() {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut first_chars = parts[0].chars();
    if let Some(c) = first_chars.next() {
        for lc in c.to_lowercase() {
            out.push(lc);
        }
        out.push_str(first_chars.as_str());
    }
    for part in &parts[1..] {
        let mut chars = part.chars();
        if let Some(c) = chars.next() {
            for uc in c.to_uppercase() {
                out.push(uc);
            }
            for lc in chars.as_str().to_lowercase().chars() {
                out.push(lc);
            }
        }
    }
    out
}
