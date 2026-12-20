use super::cognitive_profile::CognitiveProfile;
use crate::core::model::{FileInfo, FunctionInfo, MetricValue, SourceToken};
use crate::domain::ext::{Column, Extension};

pub struct Cognitive;

impl Extension for Cognitive {
    fn name(&self) -> &str {
        "cognitive"
    }

    fn needs_tokens(&self) -> bool {
        true
    }

    fn process_file(&self, file: &mut FileInfo) {
        let brace_language = is_brace_language(&file.language_names);
        let indented_language = file
            .language_names
            .iter()
            .any(|name| matches!(name.as_str(), "python" | "GDScript"));
        let gated = file.language_names.iter().any(|name| {
            matches!(
                name.as_str(),
                "cpp"
                    | "java"
                    | "csharp"
                    | "objectivec"
                    | "objective-c"
                    | "objc"
                    | "ttcn"
                    | "swift"
            )
        });
        let profile = CognitiveProfile::for_languages(&file.language_names);
        let c_family = file.language_names.first().is_some_and(|name| {
            matches!(name.as_str(), "cpp" | "objectivec" | "objective-c" | "objc")
        });
        let super_ternary = file.language_names.iter().any(|name| {
            matches!(
                name.as_str(),
                "javascript" | "js" | "typescript" | "ts" | "tsx" | "jsx" | "vue" | "svelte"
            )
        });
        let routed_tokens = route_function_tokens(file);
        for (index, function) in file.function_list.iter_mut().enumerate() {
            let value = CognitiveCounter::new(
                function.unqualified_name(),
                &file.filename,
                brace_language,
                indented_language,
                gated,
                c_family,
                super_ternary,
                profile,
            )
            .run(&routed_tokens[index]);
            function.extra.insert(
                "cognitive_complexity".to_owned(),
                MetricValue::Integer(value),
            );
        }
    }

    fn columns(&self) -> Vec<Column> {
        vec![
            Column::new("cognitive_complexity")
                .caption(" CogC ")
                .average_caption(" Avg.CogC ")
                .default(MetricValue::Integer(0)),
        ]
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FrameKind {
    Control,
    Do,
    Ternary,
    Lambda,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Head,
    ParenHead,
    BodyPending,
    Body,
}

struct Frame {
    kind: FrameKind,
    phase: Phase,
    guard: bool,
    brace_depth: i64,
    paren_depth: i64,
    bracket_depth: i64,
    braced: bool,
    false_arm: bool,
    closing: bool,
    indent: usize,
    line: i64,
}

impl Frame {
    fn new(kind: FrameKind, counter: &CognitiveCounter) -> Self {
        Self {
            kind,
            phase: if matches!(kind, FrameKind::Ternary | FrameKind::Lambda) {
                Phase::Body
            } else {
                Phase::Head
            },
            guard: false,
            brace_depth: counter.brace_depth,
            paren_depth: counter.paren_depth,
            bracket_depth: counter.bracket_depth,
            braced: false,
            false_arm: false,
            closing: false,
            indent: counter.current_indent,
            line: counter.current_line,
        }
    }
}

struct CognitiveCounter<'a> {
    function_name: &'a str,
    brace_language: bool,
    indented_language: bool,
    profile: CognitiveProfile,
    c_family: bool,
    cpp_operator_names: bool,
    header_operator_comma_followers: bool,
    super_ternary: bool,
    complexity: i64,
    frames: Vec<Frame>,
    brace_depth: i64,
    paren_depth: i64,
    bracket_depth: i64,
    object_brace_depth: i64,
    object_braces: Vec<bool>,
    interpolation_depth: usize,
    jsx_attribute_depths: Vec<i64>,
    logical: Vec<Option<String>>,
    previous: Option<String>,
    previous2: Option<String>,
    previous_line: i64,
    body_started: bool,
    pending_else_if: bool,
    do_tail: bool,
    recursed: bool,
    current_line: i64,
    current_indent: usize,
    comprehension: Option<(bool, i64)>,
    pending_logical: bool,
    pending_logical_word: bool,
}

impl<'a> CognitiveCounter<'a> {
    #[allow(clippy::too_many_arguments)]
    fn new(
        function_name: &'a str,
        filename: &str,
        brace_language: bool,
        indented_language: bool,
        gated: bool,
        c_family: bool,
        super_ternary: bool,
        profile: CognitiveProfile,
    ) -> Self {
        let lowercase = filename.to_ascii_lowercase();
        let cpp_operator_names = filename.ends_with(".C")
            || [".cpp", ".cc", ".cxx", ".hpp", ".hh", ".mm"]
                .iter()
                .any(|suffix| lowercase.ends_with(suffix));
        Self {
            function_name,
            brace_language,
            indented_language,
            profile,
            c_family,
            cpp_operator_names,
            header_operator_comma_followers: lowercase.ends_with(".h"),
            super_ternary,
            complexity: 0,
            frames: Vec::new(),
            brace_depth: 0,
            paren_depth: 0,
            bracket_depth: 0,
            object_brace_depth: 0,
            object_braces: Vec::new(),
            interpolation_depth: 0,
            jsx_attribute_depths: Vec::new(),
            logical: Vec::new(),
            previous: None,
            previous2: None,
            previous_line: 0,
            body_started: indented_language || !gated,
            pending_else_if: false,
            do_tail: false,
            recursed: false,
            current_line: 0,
            current_indent: 0,
            comprehension: None,
            pending_logical: false,
            pending_logical_word: false,
        }
    }

    fn run(mut self, tokens: &[SourceToken]) -> i64 {
        for index in 0..tokens.len() {
            let token = &tokens[index];
            if token.formal_end && !self.body_started {
                self.frames.clear();
                self.logical.clear();
                continue;
            }
            let text = token.text.as_str();
            if !self.body_started {
                if text == "{" {
                    self.body_started = true;
                    self.brace_depth = 0;
                } else if matches!(text, "=>" | "->") {
                    self.body_started = true;
                }
                self.remember(token);
                continue;
            }

            if token.line != self.previous_line && self.previous_line != 0 {
                if self.profile.is_go()
                    && self.logical_depth() == 0
                    && self.previous.as_deref().is_some_and(|previous| {
                        go_inserts_semicolon(previous, self.previous2.as_deref())
                    })
                {
                    self.clear_logical(self.logical_depth());
                }
                if !self.indented_language
                    && self.profile.newline_ends_statement()
                    && self.paren_depth == 0
                    && self.bracket_depth == 0
                    && self.previous.as_deref() != Some(",")
                    && let Some(top) = self.frames.last()
                    && !top.closing
                    && top.phase == Phase::Body
                    && !top.braced
                {
                    let ternary_in_brace_head = top.kind == FrameKind::Ternary
                        && !self.profile.paren_heads()
                        && self
                            .frames
                            .iter()
                            .rev()
                            .find(|f| f.kind != FrameKind::Ternary)
                            .is_some_and(|f| f.phase == Phase::Head);
                    if !ternary_in_brace_head {
                        self.newline_statement_end();
                    }
                }
            }
            if self.c_family && self.resolve_c_family_logical(token) {
                self.remember(token);
                continue;
            }
            self.resolve_closing_for(token);
            if !self.indented_language
                && text != "{"
                && let Some(top_idx) = self
                    .frames
                    .iter()
                    .rposition(|frame| frame.kind != FrameKind::Ternary)
                && self.frames[top_idx].phase == Phase::BodyPending
                && !(text == "if" && self.pending_else_if)
            {
                self.frames[top_idx].phase = Phase::Body;
                self.frames[top_idx].braced = false;
                self.frames[top_idx].brace_depth = self.brace_depth;
            }
            let statement_start = if self.indented_language {
                self.track_indentation(token)
            } else {
                false
            };
            if self.indented_language {
                self.process_indented_token(tokens, index, token, statement_start);
            } else {
                let recursion = self.is_recursion(tokens, index, token);
                let recursive_member_call =
                    recursion && matches!(self.previous.as_deref(), Some("." | "->" | "::" | "?."));
                if self.pending_else_if && text != "if" && !else_if_prefix_token(text) {
                    self.pending_else_if = false;
                }
                if text == "while" && self.do_tail {
                    self.do_tail = false;
                } else if text == "else" && !token.member_name {
                    let in_switch_body = self.profile.is_switch("when")
                        && next_code(tokens, index + 1).is_some_and(|next| next.text == "->");
                    let in_guard_head = self
                        .frames
                        .last()
                        .is_some_and(|frame| frame.guard && frame.phase == Phase::Head);
                    if !in_switch_body && !in_guard_head {
                        self.hybrid();
                        self.pending_else_if = true;
                    }
                } else if text == "if" && self.pending_else_if {
                    self.pending_else_if = false;
                    if let Some(top) = self
                        .frames
                        .iter_mut()
                        .rev()
                        .find(|frame| frame.kind != FrameKind::Ternary)
                    {
                        top.phase = Phase::Head;
                        top.paren_depth = self.paren_depth;
                    }
                } else if self.profile.is_else_if(text) && !token.member_name {
                    self.hybrid();
                } else if self.profile.is_structure(text)
                    && !token.member_name
                    && !token.optional
                    && !recursive_member_call
                {
                    self.structural(if self.profile.is_do_like(text) {
                        FrameKind::Do
                    } else {
                        FrameKind::Control
                    });
                    if recursion {
                        self.recursed = true;
                        self.complexity += 1;
                    }
                    if text == "guard"
                        && let Some(frame) = self.frames.last_mut()
                    {
                        frame.guard = true;
                    }
                } else if text == "?"
                    && self.profile.ternary()
                    && self.is_ternary(tokens, index, token)
                {
                    self.structural(FrameKind::Ternary);
                } else if (self.profile.is_goto(text) && !token.member_name)
                    || (self.profile.is_jump(text)
                        && !token.member_name
                        && labeled_jump(tokens, index, token.line))
                {
                    self.complexity += 1;
                } else if recursion {
                    self.recursed = true;
                    self.complexity += 1;
                }
            }

            match text {
                _ if token.jsx_attribute_end => {
                    if let Some(start) = self.jsx_attribute_depths.pop() {
                        while self.frames.last().is_some_and(|frame| {
                            frame.kind == FrameKind::Ternary && frame.paren_depth > start
                        }) {
                            self.frames.pop();
                        }
                    }
                    self.paren_depth = (self.paren_depth - 1).max(0);
                    self.retain_logical(self.logical_depth());
                }
                _ if token.jsx_markup && text.ends_with('{') => {
                    self.jsx_attribute_depths.push(self.paren_depth);
                    self.paren_depth += 1;
                }
                "(" => {
                    if !self.indented_language
                        && self.profile.paren_heads()
                        && let Some(top) = self
                            .frames
                            .iter_mut()
                            .rev()
                            .find(|frame| frame.kind != FrameKind::Ternary)
                        && top.phase == Phase::Head
                        && top.brace_depth == self.brace_depth
                        && top.paren_depth == self.paren_depth
                    {
                        top.phase = Phase::ParenHead;
                    }
                    self.paren_depth += 1;
                    self.clear_logical(self.logical_depth());
                }
                ")" => self.close_paren(),
                "[" | "<:" => {
                    self.bracket_depth += 1;
                    self.clear_logical(self.logical_depth());
                }
                "]" | ":>" => self.close_bracket(),
                "${" => {
                    self.brace_depth += 1;
                    self.interpolation_depth += 1;
                }
                "{" => {
                    if self.indented_language {
                        self.brace_depth += 1;
                    } else {
                        self.open_brace(tokens, index);
                    }
                }
                "}" => {
                    let interpolation = self.interpolation_depth > 0;
                    if interpolation {
                        self.interpolation_depth -= 1;
                        self.brace_depth = (self.brace_depth - 1).max(0);
                    }
                    let close_real_brace = !interpolation;
                    if close_real_brace {
                        if self.indented_language {
                            self.brace_depth = (self.brace_depth - 1).max(0);
                        } else {
                            if self.object_braces.pop().unwrap_or(false) {
                                self.object_brace_depth = (self.object_brace_depth - 1).max(0);
                                self.retain_logical(self.logical_depth());
                            }
                            self.close_brace();
                        }
                    } else {
                        let in_header = self
                            .frames
                            .iter()
                            .rev()
                            .find(|frame| frame.kind != FrameKind::Ternary)
                            .is_some_and(|frame| {
                                matches!(frame.phase, Phase::Head | Phase::ParenHead)
                            });
                        if !in_header {
                            self.pop_ternaries(false);
                            self.clear_logical(self.logical_depth());
                        }
                    }
                }
                ";" => self.statement_end(),
                "," => {
                    if !self.operator_comma(tokens, index) {
                        self.pop_ternaries(false);
                        self.clear_logical(self.logical_depth());
                    }
                }
                ":" => {
                    if self.previous.as_deref() != Some("?") {
                        self.conditional_alternate();
                    }
                    self.clear_logical(self.logical_depth());
                }
                "=" | ":=" | "+=" | "-=" | "*=" | "/=" | "%=" | "&=" | "|=" | "^=" | "<<="
                | ">>=" => {
                    self.clear_logical(self.logical_depth());
                }
                "return" | "yield" if !token.member_name => {
                    self.clear_logical(self.logical_depth());
                }
                _ => {}
            }
            if is_logical(text) && !token.member_name && !token.optional && !token.ignored_condition
            {
                if self.c_family && text == "&&" {
                    self.consume_c_family_and(tokens, index);
                } else {
                    self.logical_operator(text);
                }
            }
            self.remember(token);
        }
        self.complexity
    }

    fn consume_c_family_and(&mut self, tokens: &[SourceToken], index: usize) {
        let previous = self.previous.as_deref();
        if matches!(previous, Some("?" | ":"))
            || (previous == Some("=") && self.previous2.as_deref() != Some("operator"))
        {
            return;
        }
        if !in_lambda_parameters(tokens, index) {
            self.pending_logical = true;
            self.pending_logical_word = false;
        }
    }

    fn resolve_c_family_logical(&mut self, token: &SourceToken) -> bool {
        if !self.pending_logical {
            return false;
        }
        if !self.pending_logical_word && is_word(&token.text) {
            self.pending_logical_word = true;
            return true;
        }
        self.pending_logical = false;
        if !(self.pending_logical_word && matches!(token.text.as_str(), "=" | ":")) {
            self.logical_operator("&&");
        }
        self.pending_logical_word = false;
        false
    }

    fn logical_operator(&mut self, operator: &str) {
        let depth = self.logical_depth();
        if self
            .logical
            .get(depth as usize)
            .and_then(|value| value.as_ref())
            .map(String::as_str)
            != Some(operator)
        {
            self.complexity += 1;
            self.set_logical(depth, operator);
        }
    }

    fn clear_logical(&mut self, depth: i64) {
        if let Some(slot) = self.logical.get_mut(depth as usize) {
            *slot = None;
        }
    }

    fn retain_logical(&mut self, limit: i64) {
        self.logical.truncate((limit + 1) as usize);
    }

    fn set_logical(&mut self, depth: i64, operator: &str) {
        let index = depth as usize;
        if self.logical.len() <= index {
            self.logical.resize_with(index + 1, || None);
        }
        self.logical[index] = Some(operator.to_owned());
    }

    fn track_indentation(&mut self, token: &SourceToken) -> bool {
        let new_line = token.line != self.current_line;
        if new_line {
            let indent = token.indent;
            while self.frames.last().is_some_and(|frame| {
                let earlier = frame.line < token.line;
                match frame.kind {
                    FrameKind::Control | FrameKind::Do | FrameKind::Lambda => {
                        earlier && frame.indent >= indent
                    }
                    FrameKind::Ternary => {
                        earlier
                            && self.paren_depth == 0
                            && self.bracket_depth == 0
                            && self.brace_depth == 0
                    }
                }
            }) {
                self.frames.pop();
            }
        }
        self.current_line = token.line;
        self.current_indent = token.indent;
        new_line && self.previous.as_deref() != Some("\\")
    }

    fn process_indented_token(
        &mut self,
        tokens: &[SourceToken],
        index: usize,
        token: &SourceToken,
        statement_start: bool,
    ) {
        let text = token.text.as_str();
        if text == "lambda" && !token.member_name {
            self.frames.push(Frame::new(FrameKind::Lambda, self));
            return;
        }
        if text == "for" && (self.bracket_depth > 0 || self.brace_depth > 0) {
            let bracket = self.bracket_depth > 0;
            let depth = if bracket {
                self.bracket_depth
            } else {
                self.brace_depth
            };
            self.comprehension = Some((bracket, depth));
            return;
        }
        if matches!(text, "]" | "}") {
            let bracket = text == "]";
            let depth = if bracket {
                self.bracket_depth
            } else {
                self.brace_depth
            };
            if self.comprehension == Some((bracket, depth)) {
                self.comprehension = None;
            }
        }
        if self.profile.is_if(text) && !token.member_name {
            if self.comprehension.is_some() {
                return;
            }
            self.structural(if statement_start {
                FrameKind::Control
            } else {
                FrameKind::Ternary
            });
            return;
        }
        if (self.profile.is_loop(text)
            || self.profile.is_catch(text)
            || self.profile.is_switch(text))
            && statement_start
        {
            if self.profile.is_switch(text)
                && next_code(tokens, index + 1)
                    .is_some_and(|next| matches!(next.text.as_str(), "=" | "(" | "." | "["))
            {
                return;
            }
            self.structural(FrameKind::Control);
            return;
        }
        if (self.profile.is_else_if(text) || text == "else") && statement_start {
            self.hybrid();
            return;
        }
        if (self.profile.is_goto(text) && !token.member_name)
            || (self.profile.is_jump(text)
                && !token.member_name
                && labeled_jump(tokens, index, token.line))
        {
            self.complexity += 1;
        } else if self.is_recursion(tokens, index, token) {
            self.recursed = true;
            self.complexity += 1;
        }
    }

    fn structural(&mut self, kind: FrameKind) {
        if self.brace_language || self.indented_language {
            let header_ternary = kind == FrameKind::Ternary
                && self
                    .frames
                    .iter()
                    .rev()
                    .find(|frame| frame.kind != FrameKind::Ternary)
                    .is_some_and(|frame| {
                        matches!(frame.phase, Phase::Head | Phase::ParenHead)
                            && (self.paren_depth > frame.paren_depth || !self.profile.paren_heads())
                    });
            if header_ternary {
                self.complexity += self.frames.len() as i64;
            } else {
                self.complexity += 1 + self.frames.len() as i64;
            }
            self.frames.push(Frame::new(kind, self));
        } else {
            self.complexity += 1;
        }
    }

    fn hybrid(&mut self) {
        self.complexity += 1;
        if self.brace_language || self.indented_language {
            let mut frame = Frame::new(FrameKind::Control, self);
            if !self.indented_language
                && !self
                    .profile
                    .is_else_if(self.previous.as_deref().unwrap_or(""))
            {
                frame.phase = Phase::BodyPending;
            }
            self.frames.push(frame);
        }
    }

    fn is_ternary(&self, tokens: &[SourceToken], index: usize, token: &SourceToken) -> bool {
        if token.optional || token.ignored_condition || token.member_name {
            return false;
        }
        let next_index = next_code_index(tokens, index + 1);
        let next = next_index.map(|index| &tokens[index]);
        if self.profile.nullable_types()
            && let Some(next_index) = next_index
        {
            let next = &tokens[next_index];
            if is_word(&next.text) && next.line == token.line {
                let nullable_end = next_code_index(tokens, next_index + 1).is_none_or(|after| {
                    matches!(
                        tokens[after].text.as_str(),
                        "=" | ";" | "," | ")" | "{" | "}" | "in" | "=>" | ">" | ":"
                    )
                });
                if nullable_end {
                    return false;
                }
            }
        }
        if !token.space_before
            && next.is_some_and(|next| next.space_before)
            && self.previous.as_deref().is_some_and(is_type_name)
        {
            return false;
        }
        !next.is_some_and(|next| {
            let text = next.text.as_str();
            matches!(
                text,
                "?" | "."
                    | ":"
                    | ")"
                    | "]"
                    | ":>"
                    | "}"
                    | ","
                    | ";"
                    | "="
                    | ">"
                    | "<"
                    | "||"
                    | "extends"
            ) || (text == "&&" && !self.c_family)
                || (text == "super" && !self.super_ternary)
        })
    }

    fn is_recursion(&self, tokens: &[SourceToken], index: usize, token: &SourceToken) -> bool {
        if self.recursed
            || (token.member_name && token.ignored_condition)
            || self.previous.is_none()
            || token.text != self.function_name
            || next_code(tokens, index + 1).is_none_or(|next| next.text != "(")
        {
            return false;
        }
        let previous = self.previous.as_deref();
        let previous2 = self.previous2.as_deref();
        let reserved_structure = self.profile.is_structure(&token.text) || token.text == "new";
        if matches!(previous, Some("." | "->" | "::")) {
            return previous != Some("::") && matches!(previous2, Some("this" | "self" | "cls"));
        }
        if previous == Some("?.")
            && self.profile.optional_chaining()
            && !matches!(previous2, Some(")" | "!"))
        {
            return matches!(previous2, Some("this" | "self" | "cls"));
        }
        token.member_name || !(self.profile.reserved_structures() && reserved_structure)
    }

    fn open_brace(&mut self, tokens: &[SourceToken], index: usize) {
        let grouped_object = self.brace_language
            && self.previous.as_deref().is_some_and(is_logical)
            && (self.paren_depth > 0 || self.bracket_depth > 0);
        self.object_braces.push(grouped_object);
        if grouped_object {
            self.object_brace_depth += 1;
        }
        let can_open = self.frames.iter().rposition(|frame| {
            frame.kind != FrameKind::Ternary
                && matches!(frame.phase, Phase::Head | Phase::BodyPending)
                && frame.brace_depth == self.brace_depth
                && frame.paren_depth == self.paren_depth
                && frame.bracket_depth == self.bracket_depth
        });
        if let Some(index) = can_open {
            self.frames.truncate(index + 1);
            self.brace_depth += 1;
            let frame = &mut self.frames[index];
            frame.phase = Phase::Body;
            frame.braced = true;
            frame.brace_depth = self.brace_depth;
            return;
        }
        self.brace_depth += 1;
        if self.brace_language
            && (self.previous.as_deref() == Some("=>")
                || arrow_lambda(tokens, index)
                || lambda_brace(tokens, index))
        {
            let mut frame = Frame::new(FrameKind::Lambda, self);
            frame.phase = Phase::Body;
            frame.braced = true;
            frame.brace_depth = self.brace_depth;
            self.frames.push(frame);
        }
    }

    fn close_brace(&mut self) {
        let closes_frame = self.frames.last().is_some_and(|frame| {
            (frame.braced && frame.brace_depth == self.brace_depth)
                || (matches!(frame.phase, Phase::Head | Phase::BodyPending)
                    && frame.brace_depth == self.brace_depth
                    && frame.paren_depth == self.paren_depth
                    && frame.bracket_depth == self.bracket_depth)
        });
        if closes_frame
            && let Some(frame) = self.frames.pop()
            && frame.kind == FrameKind::Do
        {
            self.do_tail = true;
        }
        self.brace_depth = (self.brace_depth - 1).max(0);
        self.mark_closing_frames();
    }

    fn resolve_closing_for(&mut self, token: &SourceToken) {
        let text = token.text.as_str();
        let continues = !token.member_name
            && (text == "else"
                || self.profile.is_else_if(text)
                || self.profile.is_catch(text)
                || text == "finally"
                || (text == "while"
                    && self
                        .frames
                        .iter()
                        .any(|f| f.closing && f.kind == FrameKind::Do)));
        if continues {
            for frame in &mut self.frames {
                if frame.closing && frame.kind == FrameKind::Do && text == "while" {
                    self.do_tail = true;
                }
                frame.closing = false;
            }
        }
        while self.frames.last().is_some_and(|frame| frame.closing) {
            self.frames.pop();
        }
    }

    fn newline_statement_end(&mut self) {
        self.pop_ternaries(false);
        for frame in self.frames.iter_mut().rev() {
            if frame.braced
                || frame.brace_depth != self.brace_depth
                || frame.paren_depth != self.paren_depth
                || frame.bracket_depth != self.bracket_depth
                || !matches!(frame.phase, Phase::BodyPending | Phase::Body)
            {
                break;
            }
            frame.phase = Phase::Body;
            frame.closing = true;
        }
    }

    fn mark_closing_frames(&mut self) {
        let mut index = self.frames.len();
        while index > 0 {
            let frame = &self.frames[index - 1];
            let eligible = !frame.braced
                && matches!(frame.kind, FrameKind::Control | FrameKind::Do)
                && frame.brace_depth == self.brace_depth
                && frame.paren_depth == self.paren_depth
                && frame.bracket_depth == self.bracket_depth;
            if !eligible {
                break;
            }
            self.frames[index - 1].closing = true;
            index -= 1;
        }
    }

    fn logical_depth(&self) -> i64 {
        self.paren_depth + self.bracket_depth + self.object_brace_depth
    }

    fn statement_end(&mut self) {
        while self.frames.last().is_some_and(|frame| {
            ((matches!(frame.kind, FrameKind::Control | FrameKind::Do)
                && !frame.braced
                && matches!(frame.phase, Phase::Head | Phase::BodyPending | Phase::Body)
                && self.profile.paren_heads())
                || frame.kind == FrameKind::Ternary)
                && frame.brace_depth == self.brace_depth
                && frame.paren_depth == self.paren_depth
                && frame.bracket_depth == self.bracket_depth
        }) {
            if let Some(frame) = self.frames.pop()
                && frame.kind == FrameKind::Do
            {
                self.do_tail = true;
            }
        }
        self.clear_logical(self.logical_depth());
    }

    fn close_paren(&mut self) {
        self.paren_depth = (self.paren_depth - 1).max(0);
        if !self.indented_language
            && let Some(top) = self
                .frames
                .iter_mut()
                .rev()
                .find(|frame| frame.kind != FrameKind::Ternary)
            && top.phase == Phase::ParenHead
            && top.paren_depth == self.paren_depth
        {
            top.phase = Phase::BodyPending;
        }
        self.pop_ternaries(true);
        self.retain_logical(self.logical_depth());
    }

    fn close_bracket(&mut self) {
        self.bracket_depth = (self.bracket_depth - 1).max(0);
        self.pop_ternaries(true);
        self.retain_logical(self.logical_depth());
    }

    fn operator_comma(&self, tokens: &[SourceToken], index: usize) -> bool {
        if !self.c_family || self.previous.as_deref() != Some("operator") {
            return false;
        }
        if self.cpp_operator_names {
            return true;
        }
        self.header_operator_comma_followers
            && next_code(tokens, index + 1)
                .is_some_and(|next| matches!(next.text.as_str(), "?" | "==" | "!="))
    }

    fn pop_ternaries(&mut self, closing_bracket: bool) {
        while self
            .frames
            .last()
            .is_some_and(|frame| frame.kind == FrameKind::Ternary)
        {
            let frame = self.frames.last().expect("checked above");
            let frame_depth = frame.paren_depth + frame.bracket_depth;
            let current_depth = self.paren_depth + self.bracket_depth;
            let pop = if closing_bracket {
                frame_depth > current_depth
            } else if frame.brace_depth != self.brace_depth
                && self.previous.as_deref() != Some("`")
                && self.previous2.as_deref() != Some("`")
            {
                false
            } else {
                frame_depth > current_depth
                    || (frame_depth == current_depth && (!self.c_family || frame.false_arm))
            };
            if !pop {
                break;
            }
            self.frames.pop();
        }
    }

    fn conditional_alternate(&mut self) {
        let mut keep = self.frames.len();
        while keep > 0 {
            let index = keep - 1;
            let frame = &self.frames[index];
            if frame.kind != FrameKind::Ternary
                || frame.brace_depth != self.brace_depth
                || frame.paren_depth != self.paren_depth
                || frame.bracket_depth != self.bracket_depth
            {
                break;
            }
            if !frame.false_arm {
                self.frames.truncate(keep);
                self.frames[index].false_arm = true;
                return;
            }
            keep -= 1;
        }
        if self.c_family {
            self.frames.truncate(keep);
        }
    }

    fn remember(&mut self, token: &SourceToken) {
        self.previous2 = self.previous.replace(token.text.clone());
        self.previous = Some(token.text.clone());
        self.previous_line = token.line;
    }
}

type RoutedToken = (SourceToken, usize);

fn route_function_tokens(file: &FileInfo) -> Vec<Vec<SourceToken>> {
    let functions = &file.function_list;
    let mut routed: Vec<Vec<RoutedToken>> = functions
        .iter()
        .map(|function| align_tokens(&file.tokens, &function.tokens))
        .collect();
    let parents: Vec<Option<usize>> = (0..functions.len())
        .map(|index| parent_function(functions, index))
        .collect();
    let mut order: Vec<usize> = (0..functions.len()).collect();
    order.sort_by_key(|index| {
        let function = &functions[*index];
        (
            function.end_line - function.start_line,
            std::cmp::Reverse(function.start_line),
        )
    });
    for inner in order {
        let Some(parent) = parents[inner] else {
            continue;
        };
        let mut index = 0;
        while index < routed[inner].len() {
            if is_opening_markup(&routed[inner][index].0) {
                move_routed_token(&mut routed, inner, parent, index);
            } else {
                index += 1;
            }
        }
        for token_index in unmatched_closing_delimiters(&routed[inner])
            .into_iter()
            .rev()
        {
            move_routed_token(&mut routed, inner, parent, token_index);
        }
        let attribute_ends: Vec<usize> = routed[inner]
            .iter()
            .enumerate()
            .filter(|(_, (token, _))| token.jsx_attribute_end)
            .map(|(index, _)| index)
            .collect();
        for token_index in attribute_ends {
            copy_routed_token(&mut routed, inner, parent, token_index);
        }
        route_arrow_colons(&mut routed, inner, parent, &functions[inner]);
    }
    let discard_arrows = file
        .language_names
        .iter()
        .any(|name| matches!(name.as_str(), "javascript" | "js" | "jsx"));
    for (index, function) in functions.iter().enumerate() {
        strip_discarded_declarations(
            function,
            functions,
            index,
            discard_arrows,
            &mut routed[index],
        );
        strip_overload_signatures(&mut routed[index]);
    }
    routed
        .into_iter()
        .map(|tokens| tokens.into_iter().map(|(token, _)| token).collect())
        .collect()
}

fn strip_overload_signatures(tokens: &mut Vec<RoutedToken>) {
    if !tokens.iter().any(|(token, _)| token.text == "class") {
        return;
    }
    let mut ranges = Vec::new();
    for semicolon in 1..tokens.len() {
        if tokens[semicolon].0.text != ";" || tokens[semicolon - 1].0.text != ")" {
            continue;
        }
        let Some(open) = matching_paren_back(tokens, semicolon - 1) else {
            continue;
        };
        let Some(start) = method_start_before_paren(tokens, open) else {
            continue;
        };
        if !valid_declaration_prefix(tokens, start)
            || !tokens[..start]
                .iter()
                .any(|(token, _)| token.text == "class")
        {
            continue;
        }
        ranges.push((start, semicolon + 1));
    }
    if ranges.is_empty() {
        return;
    }
    let mut filtered = Vec::with_capacity(tokens.len());
    for (index, token) in tokens.drain(..).enumerate() {
        if !ranges
            .iter()
            .any(|(start, end)| index >= *start && index < *end)
        {
            filtered.push(token);
        }
    }
    *tokens = filtered;
}

fn method_start_before_paren(tokens: &[RoutedToken], open: usize) -> Option<usize> {
    if open == 0 {
        return None;
    }
    let mut name_end = open - 1;
    if tokens[name_end].0.text == ">" {
        let mut angles = 0_usize;
        let mut open_angle = None;
        for index in (0..=name_end).rev() {
            match tokens[index].0.text.as_str() {
                ">" => angles += 1,
                "<" => {
                    angles = angles.saturating_sub(1);
                    if angles == 0 {
                        open_angle = Some(index);
                        break;
                    }
                }
                _ => {}
            }
        }
        name_end = open_angle?.checked_sub(1)?;
    }
    let start = if tokens[name_end].0.text == "]" {
        let mut brackets = 0_usize;
        let mut start = None;
        for index in (0..=name_end).rev() {
            match tokens[index].0.text.as_str() {
                "]" => brackets += 1,
                "[" => {
                    brackets = brackets.saturating_sub(1);
                    if brackets == 0 {
                        start = Some(index);
                        break;
                    }
                }
                _ => {}
            }
        }
        start?
    } else {
        name_end
    };
    if !matches!(
        tokens[start].0.text.as_str(),
        "[" | "static"
            | "async"
            | "public"
            | "private"
            | "protected"
            | "readonly"
            | "get"
            | "set"
            | "override"
            | "abstract"
            | "declare"
    ) && matches!(
        tokens[start].0.text.as_str(),
        "if" | "for"
            | "while"
            | "switch"
            | "catch"
            | "function"
            | "return"
            | "new"
            | "else"
            | "do"
            | "try"
            | "finally"
            | "with"
    ) {
        return None;
    }
    Some(start)
}

fn valid_declaration_prefix(tokens: &[RoutedToken], start: usize) -> bool {
    start == 0
        || matches!(
            tokens[start - 1].0.text.as_str(),
            "{" | "}"
                | ";"
                | "static"
                | "async"
                | "public"
                | "private"
                | "protected"
                | "readonly"
                | "get"
                | "set"
                | "override"
                | "abstract"
                | "declare"
        )
}

fn matching_paren_back(tokens: &[RoutedToken], close: usize) -> Option<usize> {
    let mut depth = 0_usize;
    for index in (0..=close).rev() {
        let token = &tokens[index].0;
        if token.jsx_markup {
            continue;
        }
        match token.text.as_str() {
            ")" => depth += 1,
            "(" => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

fn route_arrow_colons(
    routed: &mut [Vec<RoutedToken>],
    inner: usize,
    parent: usize,
    child: &FunctionInfo,
) {
    let arrow_order = routed[parent]
        .iter()
        .enumerate()
        .filter(|(_, (token, _))| {
            token.text == "=>" && token.line >= child.start_line && token.line <= child.end_line
        })
        .filter(|(index, _)| {
            routed[parent]
                .get(index + 1)
                .is_some_and(|(token, _)| token.text != "{")
        })
        .map(|(_, (_, order))| *order)
        .max();
    let Some(arrow_order) = arrow_order else {
        return;
    };
    let mut ternary_depth = 0_usize;
    let mut colons = Vec::new();
    for (index, (token, order)) in routed[inner].iter().enumerate() {
        if *order <= arrow_order || token.jsx_markup {
            continue;
        }
        match token.text.as_str() {
            "?" => ternary_depth += 1,
            ":" if ternary_depth > 0 => ternary_depth -= 1,
            ":" => colons.push(index),
            _ => {}
        }
    }
    for index in colons.into_iter().rev() {
        move_routed_token(routed, inner, parent, index);
    }
}

fn strip_discarded_declarations(
    function: &FunctionInfo,
    functions: &[FunctionInfo],
    current: usize,
    discard_arrows: bool,
    tokens: &mut Vec<RoutedToken>,
) {
    let mut filtered = Vec::with_capacity(tokens.len());
    let mut index = 0;
    let mut parentheses = Vec::new();
    while index < tokens.len() {
        let token = &tokens[index].0;
        if !token.jsx_markup {
            match token.text.as_str() {
                "(" => parentheses
                    .push(index > 0 && is_control_header_keyword(&tokens[index - 1].0.text)),
                ")" => {
                    parentheses.pop();
                }
                _ => {}
            }
        }
        if token.text == "function"
            && !token.member_name
            && token.line > function.start_line
            && !parentheses.iter().any(|control| *control)
            && let Some(end) = function_declaration_end(tokens, index)
        {
            index = end;
            continue;
        }
        if discard_arrows
            && token.text == "=>"
            && !functions.iter().enumerate().any(|(index, candidate)| {
                index != current
                    && token.line >= candidate.start_line
                    && token.line <= candidate.end_line
            })
            && !parentheses.iter().any(|control| *control)
            && let Some(end) = arrow_declaration_end(tokens, index)
        {
            index = end;
            continue;
        }
        filtered.push(tokens[index].clone());
        index += 1;
    }
    *tokens = filtered;
}

fn arrow_declaration_end(tokens: &[RoutedToken], start: usize) -> Option<usize> {
    if tokens
        .get(start + 1)
        .is_some_and(|(token, _)| token.text == "{")
    {
        return matching_brace(tokens, start + 1).map(|close| close + 1);
    }
    let mut parens = 0_usize;
    let mut brackets = 0_usize;
    let mut braces = 0_usize;
    for (index, (token, _)) in tokens.iter().enumerate().skip(start + 1) {
        if token.jsx_markup {
            continue;
        }
        match token.text.as_str() {
            "(" => parens += 1,
            ")" if parens > 0 => parens -= 1,
            "[" => brackets += 1,
            "]" if brackets > 0 => brackets -= 1,
            "{" => braces += 1,
            "}" if braces > 0 => braces -= 1,
            ")" | "]" | "}" | ";" | "," if parens == 0 && brackets == 0 && braces == 0 => {
                return Some(index);
            }
            _ => {}
        }
    }
    None
}

fn is_control_header_keyword(text: &str) -> bool {
    matches!(text, "if" | "for" | "while" | "switch" | "catch" | "with")
}

fn function_declaration_end(tokens: &[RoutedToken], start: usize) -> Option<usize> {
    let mut parens = 0_usize;
    let mut brackets = 0_usize;
    let mut braces = 0_usize;
    for (index, (token, _)) in tokens.iter().enumerate().skip(start + 1) {
        if token.jsx_markup {
            continue;
        }
        match token.text.as_str() {
            "(" => parens += 1,
            ")" => parens = parens.saturating_sub(1),
            "[" => brackets += 1,
            "]" => brackets = brackets.saturating_sub(1),
            "{" if parens == 0 && brackets == 0 && braces == 0 => {
                return matching_brace(tokens, index).map(|close| close + 1);
            }
            "{" => braces += 1,
            "}" => braces = braces.saturating_sub(1),
            ";" if parens == 0 && brackets == 0 && braces == 0 => return Some(index + 1),
            _ => {}
        }
    }
    None
}

fn matching_brace(tokens: &[RoutedToken], open: usize) -> Option<usize> {
    let mut depth = 0_usize;
    for (index, (token, _)) in tokens.iter().enumerate().skip(open) {
        if token.jsx_markup {
            continue;
        }
        match token.text.as_str() {
            "{" | "${" => depth += 1,
            "}" => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

fn align_tokens(global: &[SourceToken], tokens: &[SourceToken]) -> Vec<RoutedToken> {
    let mut cursor = 0;
    tokens
        .iter()
        .map(|token| {
            let position = (cursor..global.len()).find(|index| same_token(&global[*index], token));
            if let Some(position) = position {
                cursor = position + 1;
                (token.clone(), position)
            } else {
                (token.clone(), usize::MAX)
            }
        })
        .collect()
}

fn same_token(left: &SourceToken, right: &SourceToken) -> bool {
    left.text == right.text
        && left.line == right.line
        && left.jsx_markup == right.jsx_markup
        && left.jsx_child_brace == right.jsx_child_brace
        && left.jsx_attribute_end == right.jsx_attribute_end
}

fn parent_function(functions: &[FunctionInfo], inner: usize) -> Option<usize> {
    let child = &functions[inner];
    (0..functions.len())
        .filter(|index| {
            *index != inner
                && functions[*index].start_line <= child.start_line
                && functions[*index].end_line >= child.end_line
                && (functions[*index].start_line < child.start_line
                    || functions[*index].end_line > child.end_line)
        })
        .min_by_key(|index| {
            let function = &functions[*index];
            (
                function.end_line - function.start_line,
                std::cmp::Reverse(function.start_line),
            )
        })
}

fn is_opening_markup(token: &SourceToken) -> bool {
    token.jsx_markup
        && token.text.trim_start().starts_with('<')
        && !token.text.trim_start().starts_with("</")
}

fn unmatched_closing_delimiters(tokens: &[RoutedToken]) -> Vec<usize> {
    let mut parens = 0_usize;
    let mut brackets = 0_usize;
    let mut braces = 0_usize;
    let mut unmatched = Vec::new();
    for (index, (token, _)) in tokens.iter().enumerate() {
        if token.jsx_markup {
            continue;
        }
        match token.text.as_str() {
            "(" => parens += 1,
            "[" => brackets += 1,
            "{" | "${" => braces += 1,
            ")" if parens > 0 => parens -= 1,
            "]" if brackets > 0 => brackets -= 1,
            "}" if braces > 0 => braces -= 1,
            ")" | "]" | "}" => unmatched.push(index),
            _ => {}
        }
    }
    unmatched
}

fn move_routed_token(routed: &mut [Vec<RoutedToken>], from: usize, to: usize, token_index: usize) {
    let (token, order) = routed[from].remove(token_index);
    let insertion = routed[to]
        .iter()
        .position(|(_, candidate)| *candidate > order)
        .unwrap_or(routed[to].len());
    routed[to].insert(insertion, (token, order));
}

fn copy_routed_token(routed: &mut [Vec<RoutedToken>], from: usize, to: usize, token_index: usize) {
    let (token, order) = routed[from][token_index].clone();
    if routed[to].iter().any(|(candidate, candidate_order)| {
        *candidate_order == order && candidate.text == token.text && candidate.jsx_attribute_end
    }) {
        return;
    }
    let insertion = routed[to]
        .iter()
        .position(|(_, candidate)| *candidate > order)
        .unwrap_or(routed[to].len());
    routed[to].insert(insertion, (token, order));
}

fn go_inserts_semicolon(previous: &str, previous2: Option<&str>) -> bool {
    if matches!(
        previous,
        "case"
            | "chan"
            | "const"
            | "default"
            | "defer"
            | "else"
            | "for"
            | "func"
            | "go"
            | "goto"
            | "if"
            | "import"
            | "interface"
            | "map"
            | "package"
            | "range"
            | "select"
            | "struct"
            | "switch"
            | "type"
            | "var"
    ) {
        return false;
    }
    if previous == "." {
        return previous2.is_some_and(|token| {
            token
                .chars()
                .next()
                .is_some_and(|character| character.is_ascii_digit())
        });
    }
    previous.chars().next().is_some_and(|character| {
        character.is_alphanumeric() || matches!(character, '_' | '\'' | '"' | '`')
    }) || matches!(
        previous,
        "break" | "continue" | "fallthrough" | "return" | "++" | "--" | ")" | "]" | "}"
    )
}

fn next_code_index(tokens: &[SourceToken], mut index: usize) -> Option<usize> {
    while index < tokens.len() {
        if !tokens[index].text.trim().is_empty() {
            return Some(index);
        }
        index += 1;
    }
    None
}

fn next_code(tokens: &[SourceToken], index: usize) -> Option<&SourceToken> {
    next_code_index(tokens, index).map(|index| &tokens[index])
}

fn arrow_lambda(tokens: &[SourceToken], index: usize) -> bool {
    let Some(arrow) = previous_code(tokens, index) else {
        return false;
    };
    if tokens[arrow].text != "->" {
        return false;
    }
    let Some(before) = previous_code(tokens, arrow) else {
        return false;
    };
    if matches!(tokens[before].text.as_str(), ")" | "]") {
        return true;
    }
    if !is_word(&tokens[before].text) {
        return false;
    }
    for previous in (0..arrow).rev() {
        match tokens[previous].text.as_str() {
            "case" | "default" => return false,
            ":" | ";" | "{" | "}" => return true,
            _ => {}
        }
    }
    true
}

fn lambda_brace(tokens: &[SourceToken], index: usize) -> bool {
    let Some(previous) = previous_code(tokens, index) else {
        return false;
    };
    if tokens[previous].text == ")" {
        return lambda_parameters(tokens, previous);
    }
    if tokens[previous].text == "]" {
        return lambda_capture(tokens, previous);
    }
    let mut cursor = previous;
    for _ in 0..12 {
        if tokens[cursor].text == ")" {
            return lambda_parameters(tokens, cursor);
        }
        let Some(before) = previous_code(tokens, cursor) else {
            return false;
        };
        if !is_word(&tokens[cursor].text) && !matches!(tokens[cursor].text.as_str(), "->" | "::") {
            return false;
        }
        cursor = before;
    }
    false
}

fn in_lambda_parameters(tokens: &[SourceToken], index: usize) -> bool {
    let mut nested = 0_usize;
    for cursor in (0..index).rev() {
        match tokens[cursor].text.as_str() {
            ")" => nested += 1,
            "(" => {
                if nested > 0 {
                    nested -= 1;
                    continue;
                }
                let Some(close) = previous_code(tokens, cursor) else {
                    return false;
                };
                return tokens[close].text == "]" && lambda_capture(tokens, close);
            }
            _ => {}
        }
    }
    false
}

fn lambda_parameters(tokens: &[SourceToken], close: usize) -> bool {
    let Some(open) = matching_open(tokens, close, "(", ")") else {
        return false;
    };
    let Some(capture_close) = previous_code(tokens, open) else {
        return false;
    };
    tokens[capture_close].text == "]" && lambda_capture(tokens, capture_close)
}

fn lambda_capture(tokens: &[SourceToken], close: usize) -> bool {
    let Some(open) = matching_open(tokens, close, "[", "]") else {
        return false;
    };
    if tokens.get(open + 1).is_some_and(|token| token.text == "[") {
        return false;
    }
    let Some(prefix) = previous_code(tokens, open) else {
        return true;
    };
    matches!(
        tokens[prefix].text.as_str(),
        "=" | "(" | "[" | "{" | "," | "return" | "=>" | "->" | "+"
    )
}

fn matching_open(
    tokens: &[SourceToken],
    close: usize,
    open: &str,
    close_text: &str,
) -> Option<usize> {
    let mut depth = 0_usize;
    for index in (0..=close).rev() {
        if tokens[index].text == close_text {
            depth += 1;
        } else if tokens[index].text == open {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return Some(index);
            }
        }
    }
    None
}

fn previous_code(tokens: &[SourceToken], mut index: usize) -> Option<usize> {
    while index > 0 {
        index -= 1;
        if !tokens[index].text.trim().is_empty() {
            return Some(index);
        }
    }
    None
}

fn else_if_prefix_token(text: &str) -> bool {
    if matches!(text, "[" | "]" | "<:" | ":>" | ":") {
        return true;
    }
    is_word(text)
        && !matches!(
            text,
            "else" | "if" | "for" | "while" | "switch" | "catch" | "return" | "break" | "continue"
        )
}

fn is_word(text: &str) -> bool {
    text.chars()
        .next()
        .is_some_and(|character| character.is_alphabetic() || character == '_')
}

fn labeled_jump(tokens: &[SourceToken], index: usize, line: i64) -> bool {
    next_code(tokens, index + 1)
        .is_some_and(|next| next.text != ";" && next.text != "}" && next.line == line)
}

fn is_type_name(text: &str) -> bool {
    matches!(
        text,
        "int"
            | "char"
            | "bool"
            | "boolean"
            | "string"
            | "float"
            | "double"
            | "long"
            | "short"
            | "byte"
            | "void"
            | "auto"
            | "const"
            | "unsigned"
            | "signed"
    ) || text.chars().next().is_some_and(char::is_uppercase)
}

fn is_logical(text: &str) -> bool {
    matches!(text, "&&" | "||" | "and" | "or")
}

fn is_brace_language(languages: &[String]) -> bool {
    languages.iter().any(|language| {
        matches!(
            language.as_str(),
            "c" | "cpp"
                | "java"
                | "csharp"
                | "objectivec"
                | "javascript"
                | "js"
                | "typescript"
                | "ts"
                | "tsx"
                | "jsx"
                | "vue"
                | "svelte"
                | "go"
                | "rust"
                | "kotlin"
                | "swift"
                | "scala"
                | "php"
                | "perl"
                | "r"
                | "R"
                | "solidity"
                | "zig"
                | "ttcn"
                | "twig"
                | "groovy"
                | "dart"
        )
    })
}
