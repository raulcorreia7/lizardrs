use super::expression::{ends_expression, starts_statement, JsToken};

fn is_headed(token: &str) -> bool {
    matches!(token, "if" | "for" | "while" | "with" | "switch" | "catch")
}

fn is_unheaded(token: &str) -> bool {
    matches!(token, "else" | "do" | "try" | "finally")
}

fn is_opener(token: &str) -> bool {
    matches!(token, "(" | "[")
}

fn is_closer(token: &str) -> bool {
    matches!(token, ")" | "]")
}

fn is_postfix(token: &str) -> bool {
    matches!(token, "++" | "--" | "!")
}

fn is_tracked(token: &str) -> bool {
    is_headed(token)
        || is_unheaded(token)
        || is_opener(token)
        || is_closer(token)
        || is_postfix(token)
        || matches!(token, "{" | "${" | "}" | "await")
}

fn is_restricted(token: &str) -> bool {
    matches!(token, "return" | "break" | "continue" | "yield")
}

fn is_unfinished(token: &str) -> bool {
    matches!(
        token,
        "var" | "let" | "const" | "case" | "function" | "class" | "extends"
    )
}

fn is_not_value(token: &str) -> bool {
    is_restricted(token) || is_unfinished(token) || token == "throw"
}

fn is_member_access(token: &str) -> bool {
    matches!(token, "." | "?.")
}

fn is_value_word(token: &str) -> bool {
    matches!(token, "return" | "throw" | "default" | "var" | "let" | "const")
}

fn is_block_prefix(token: &str) -> bool {
    matches!(token, ";" | "{" | "void")
}

fn is_assertion(token: &str) -> bool {
    matches!(token, "as" | "satisfies")
}

fn is_asserted_type(token: &str) -> bool {
    matches!(token, "const" | "void")
}

fn is_special_end(token: &str) -> bool {
    is_postfix(token) || is_asserted_type(token) || is_unfinished(token)
}

/// Whether a `{` after this token opens an object literal (`x = {`).
pub fn opens_object(previous: &str, prev_type_arg_end: bool) -> bool {
    is_value_word(previous)
        || !(is_block_prefix(previous)
            || previous.ends_with('>')
            || ends_expression(previous, prev_type_arg_end))
}

/// Shared runtime signals exchanged between `TypeScriptStates` and `ImpliedSemicolons`.
#[derive(Clone, Debug, Default)]
pub struct RuntimeSignals {
    pub closed_class_expression: bool,
    pub last_closed_function_body_id: u64,
    pub last_closed_function_body_braceless: bool,
    pub last_closed_function_operand_id: u64,
}

#[derive(Clone, Copy, Debug)]
struct BlockSnapshot {
    groups: usize,
    head: Option<usize>,
    open_loops: usize,
    loop_ends: bool,
    is_object: bool,
}

/// Exact port of Python `ImpliedSemicolons` from `javascript_statements.py`.
#[derive(Clone, Debug)]
pub struct ImpliedSemicolons {
    pub before_token: bool,
    pub while_closes_do_body: bool,
    pub opens_object: bool,
    blocks: Vec<BlockSnapshot>,
    groups: usize,
    head: Option<usize>,
    open_loops: usize,
    loop_ends: bool,
    is_object: bool,
    previous: String,
    previous_type_arg_end: bool,
    before_previous: String,
    last_line: i64,
    head_starts: bool,
    body_starts: bool,
    label_starts: bool,
    postfix: bool,
    object_ended: bool,
    last_closed_body_id: u64,
    last_closed_operand_id: u64,
    loop_ended: bool,
    found: bool,
    busy: bool,
    head_started: bool,
    body_started: bool,
    label_started: bool,
}

impl ImpliedSemicolons {
    pub fn new() -> Self {
        Self {
            before_token: false,
            while_closes_do_body: false,
            opens_object: false,
            blocks: Vec::new(),
            groups: 0,
            head: None,
            open_loops: 0,
            loop_ends: false,
            is_object: false,
            previous: ";".to_owned(),
            previous_type_arg_end: false,
            before_previous: ";".to_owned(),
            last_line: 0,
            head_starts: false,
            body_starts: false,
            label_starts: false,
            postfix: false,
            object_ended: false,
            last_closed_body_id: 0,
            last_closed_operand_id: 0,
            loop_ended: false,
            found: false,
            busy: false,
            head_started: false,
            body_started: false,
            label_started: false,
        }
    }

    /// Observe one code token at `line`, updating `self.before_token`.
    /// Call right BEFORE feeding `tok` to `AnalysisContext` / `extensions`, using the line
    /// that `tok` lands on (after any newlines inside `tok`, matching Python `context.current_line`).
    pub fn step(&mut self, tok: &JsToken, line: i64, signals: &mut RuntimeSignals) -> bool {
        let text = tok.text.as_str();
        let tracked = is_tracked(text);
        if tracked || self.busy || line != self.last_line {
            if text == "}" {
                self.last_closed_operand_id = signals.last_closed_function_operand_id;
            }
            if self.busy || line != self.last_line || text == "}" {
                if self.previous == "}"
                    && signals.closed_class_expression
                    && text != "else"
                    && !(text == "while" && self.open_loops > 0)
                {
                    self.object_ended = true;
                }
                if self.found {
                    self.found = false;
                    self.before_token = false;
                }
                if self.loop_ended {
                    self.found = text != ";";
                } else if self.groups > 0 || self.head_starts || self.body_starts {
                    // Wait for group/head/body.
                } else if self.previous == "}"
                    && self.braceless_declaration_closed(signals)
                {
                    self.found = !matches!(text, "else" | ";");
                } else if self.previous != "}"
                    || self.object_ended
                    || (self.function_closed(signals)
                        && text != "else"
                        && !(text == "while" && self.open_loops > 0))
                {
                    if text == "}" {
                        self.found = expression_ended(
                            &self.previous,
                            self.previous_type_arg_end,
                            &self.before_previous,
                            self.postfix,
                        );
                    } else if line == self.last_line {
                        // Same line.
                    } else if is_restricted(&self.previous)
                        && !is_member_access(&self.before_previous)
                    {
                        self.found = text != ";" && starts_line(tok, line, self.last_line);
                    } else {
                        self.found = expression_ended(
                            &self.previous,
                            self.previous_type_arg_end,
                            &self.before_previous,
                            self.postfix,
                        ) && starts_statement(text)
                            && starts_line(tok, line, self.last_line);
                    }
                }
                if self.found {
                    self.before_token = true;
                }
            }

            let was_busy = self.busy;
            self.busy = self.found;
            if was_busy {
                self.head_started = self.head_starts;
                self.body_started = self.body_starts;
                self.label_started = self.label_starts;
                self.head_starts = false;
                self.body_starts = false;
                self.label_starts = false;
                self.loop_ended = false;
            }

            if tracked || was_busy {
                if is_opener(text) {
                    if self.head_started && text == "(" {
                        self.head = Some(self.groups);
                    }
                    self.groups += 1;
                } else if is_closer(text) {
                    self.groups = self.groups.saturating_sub(1);
                    if self.head == Some(self.groups) {
                        self.head = None;
                        self.loop_ended = self.loop_ends;
                        self.body_starts = !self.loop_ends;
                        self.loop_ends = false;
                        self.busy = true;
                    }
                } else if text == "}" {
                    signals.closed_class_expression = false;
                    self.object_ended = !self.blocks.is_empty() && self.is_object;
                    if let Some(snap) = self.blocks.pop() {
                        self.groups = snap.groups;
                        self.head = snap.head;
                        self.open_loops = snap.open_loops;
                        self.loop_ends = snap.loop_ends;
                        self.is_object = snap.is_object;
                    }
                    if self.groups == 0 && !self.object_ended {
                        self.last_closed_body_id = signals.last_closed_function_body_id;
                        self.busy = true;
                    }
                } else if matches!(text, "{" | "${") {
                    self.blocks.push(BlockSnapshot {
                        groups: self.groups,
                        head: self.head,
                        open_loops: self.open_loops,
                        loop_ends: self.loop_ends,
                        is_object: self.is_object,
                    });
                    self.is_object = object_starts(
                        tok,
                        &self.previous,
                        self.previous_type_arg_end,
                        &self.before_previous,
                        self.groups,
                        line == self.last_line,
                    );
                    self.opens_object = self.is_object;
                    self.groups = if self.is_object || text == "${" || tok.flags.jsx_child_brace {
                        1
                    } else {
                        0
                    };
                    self.head = None;
                    self.open_loops = 0;
                    self.loop_ends = false;
                } else if is_postfix(text) {
                    self.postfix = line == self.last_line
                        && (value_ended(
                            &self.previous,
                            self.previous_type_arg_end,
                            &self.before_previous,
                            self.postfix,
                        ) || (self.previous == "}"
                            && text == "!"
                            && signals.last_closed_function_operand_id
                                != self.last_closed_operand_id))
                        && !(self.head_started || self.body_started);
                } else if tracked && !is_member_access(&self.before_previous_for_tracked()) {
                    if is_headed(text) {
                        self.head_starts = true;
                        self.busy = true;
                        if text == "while" {
                            self.while_closes_do_body = self.open_loops > 0 && !self.body_started;
                            if self.while_closes_do_body {
                                self.open_loops -= 1;
                                self.loop_ends = true;
                            }
                        }
                    } else if is_unheaded(text) {
                        self.body_starts = true;
                        self.busy = true;
                        if text == "do" {
                            self.open_loops += 1;
                        }
                    } else if self.head_started {
                        // `for await (...)`
                        self.head_starts = true;
                        self.busy = true;
                    }
                } else if self.body_started {
                    self.label_starts = true;
                    self.busy = true;
                } else if self.label_started && text == ":" {
                    self.body_starts = true;
                    self.busy = true;
                }
                if was_busy {
                    self.head_started = false;
                    self.body_started = false;
                    self.label_started = false;
                }
            }
            self.last_line = line;
        }
        self.before_previous = std::mem::replace(&mut self.previous, text.to_owned());
        self.previous_type_arg_end = tok.flags.type_arg_end;
        self.before_token
    }

    fn before_previous_for_tracked(&self) -> String {
        // In Python: `elif tracked and previous not in MEMBER_ACCESS:` — checks `previous`!
        self.previous.clone()
    }

    fn function_closed(&self, signals: &RuntimeSignals) -> bool {
        signals.last_closed_function_body_id != self.last_closed_body_id
            && !signals.last_closed_function_body_braceless
    }

    fn braceless_declaration_closed(&self, signals: &RuntimeSignals) -> bool {
        signals.last_closed_function_body_id != self.last_closed_body_id
            && signals.last_closed_function_body_braceless
    }
}

fn starts_line(tok: &JsToken, line: i64, last_line: i64) -> bool {
    let newlines = tok.text.bytes().filter(|&b| b == b'\n').count() as i64;
    line - newlines != last_line && !tok.flags.jsx_child_brace
}

fn expression_ended(
    previous: &str,
    prev_type_arg_end: bool,
    before_previous: &str,
    postfix: bool,
) -> bool {
    if is_member_access(before_previous) {
        return true;
    }
    if is_special_end(previous) {
        if is_postfix(previous) {
            return postfix;
        }
        if is_asserted_type(previous) && is_assertion(before_previous) {
            return true;
        }
        if is_unfinished(previous) {
            return false;
        }
    }
    ends_expression(previous, prev_type_arg_end)
}

fn value_ended(
    previous: &str,
    prev_type_arg_end: bool,
    before_previous: &str,
    postfix: bool,
) -> bool {
    if is_postfix(previous) {
        return postfix;
    }
    is_member_access(before_previous)
        || (previous != "}"
            && !is_not_value(previous)
            && ends_expression(previous, prev_type_arg_end))
}

fn object_starts(
    tok: &JsToken,
    previous: &str,
    prev_type_arg_end: bool,
    before_previous: &str,
    groups: usize,
    same_line: bool,
) -> bool {
    if tok.text != "{" || tok.flags.jsx_child_brace {
        return false;
    }
    if previous == ":" {
        return groups > 0;
    }
    if is_member_access(before_previous) && !is_opener(previous) {
        return false;
    }
    if is_value_word(previous) {
        return same_line;
    }
    opens_object(previous, prev_type_arg_end)
}
