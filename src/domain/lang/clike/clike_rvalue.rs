use crate::lex::Token;

pub struct ReferenceClassifier {
    inner: OwnedInner,
}

struct OwnedInner {
    recognize_references: bool,
    count_and: bool,
    state: State,
    events: Events,
    deduction: Deduction,
    before_last: String,
    last: String,
    type_before_paren: bool,
    typedef_and_count: i64,
    headers: Vec<LambdaHeader>,
    groups: Vec<char>,
    current_lambda: Option<usize>,
    adjustment: i64,
}

impl ReferenceClassifier {
    pub fn new(recognize_references: bool, count_and: bool) -> Self {
        Self {
            inner: OwnedInner {
                recognize_references,
                count_and,
                state: State::Global,
                events: Events::Idle,
                deduction: Deduction::Unknown,
                before_last: String::new(),
                last: String::new(),
                type_before_paren: false,
                typedef_and_count: 0,
                headers: Vec::new(),
                groups: Vec::new(),
                current_lambda: None,
                adjustment: 0,
            },
        }
    }

    pub fn process(&mut self, token: &Token) -> i64 {
        if !token.is_code() {
            return 0;
        }
        let countable = self.inner.count_and
            && token.text == "&&"
            && !token.ignored_condition
            && !token.member_name;
        let text = token.text.as_str();
        self.inner.adjustment = 0;
        if self.inner.events.contains(text) {
            let mut view = BorrowedView {
                recognize_references: self.inner.recognize_references,
                state: &mut self.inner.state,
                events: &mut self.inner.events,
                deduction: &mut self.inner.deduction,
                before_last: self.inner.before_last.as_str(),
                last: self.inner.last.as_str(),
                type_before_paren: &mut self.inner.type_before_paren,
                typedef_and_count: &mut self.inner.typedef_and_count,
                headers: &mut self.inner.headers,
                groups: &mut self.inner.groups,
                current_lambda: &mut self.inner.current_lambda,
                adjustment: &mut self.inner.adjustment,
            };
            view.dispatch(text, countable);
        }
        std::mem::swap(&mut self.inner.before_last, &mut self.inner.last);
        self.inner.last.clear();
        self.inner.last.push_str(text);
        self.inner.adjustment
    }
}

pub struct BorrowedReferenceClassifier<'a> {
    recognize_references: bool,
    count_and: bool,
    state: State,
    events: Events,
    deduction: Deduction,
    before_last: &'a str,
    last: &'a str,
    type_before_paren: bool,
    typedef_and_count: i64,
    headers: Vec<LambdaHeader>,
    groups: Vec<char>,
    current_lambda: Option<usize>,
    adjustment: i64,
}

impl<'a> BorrowedReferenceClassifier<'a> {
    pub fn new(recognize_references: bool, count_and: bool) -> Self {
        Self {
            recognize_references,
            count_and,
            state: State::Global,
            events: Events::Idle,
            deduction: Deduction::Unknown,
            before_last: "",
            last: "",
            type_before_paren: false,
            typedef_and_count: 0,
            headers: Vec::new(),
            groups: Vec::new(),
            current_lambda: None,
            adjustment: 0,
        }
    }

    /// Returns `true` without entering the state machine when `text` cannot trigger any
    /// transition in the current `Events` mask (99%+ of C/C++ tokens).
    #[inline]
    pub fn fast_pass(&mut self, text: &'a str) -> bool {
        if !self.events.contains(text) {
            self.before_last = self.last;
            self.last = text;
            return true;
        }
        false
    }

    #[inline]
    pub fn process_str(&mut self, text: &'a str) -> i64 {
        self.adjustment = 0;
        if self.events.contains(text) {
            let countable = self.count_and && text == "&&";
            let mut view = BorrowedView {
                recognize_references: self.recognize_references,
                state: &mut self.state,
                events: &mut self.events,
                deduction: &mut self.deduction,
                before_last: self.before_last,
                last: self.last,
                type_before_paren: &mut self.type_before_paren,
                typedef_and_count: &mut self.typedef_and_count,
                headers: &mut self.headers,
                groups: &mut self.groups,
                current_lambda: &mut self.current_lambda,
                adjustment: &mut self.adjustment,
            };
            view.dispatch(text, countable);
        }
        self.before_last = self.last;
        self.last = text;
        self.adjustment
    }
}

struct BorrowedView<'b> {
    recognize_references: bool,
    state: &'b mut State,
    events: &'b mut Events,
    deduction: &'b mut Deduction,
    before_last: &'b str,
    last: &'b str,
    type_before_paren: &'b mut bool,
    typedef_and_count: &'b mut i64,
    headers: &'b mut Vec<LambdaHeader>,
    groups: &'b mut Vec<char>,
    current_lambda: &'b mut Option<usize>,
    adjustment: &'b mut i64,
}

impl<'b> BorrowedView<'b> {
    #[inline]
    fn set_state(&mut self, state: State, events: Events) {
        *self.state = state;
        *self.events = events;
    }

    #[inline]
    fn deduct(&mut self) {
        *self.adjustment -= 1;
    }

    fn dispatch(&mut self, text: &str, countable_and: bool) {
        match *self.state {
            State::Global => self.state_global(text, countable_and),
            State::RValueRef => self.r_value_ref(text, countable_and),
            State::ReferenceEnd => self.read_reference_end(text, countable_and),
            State::UnnamedReferenceEnd => self.read_unnamed_reference_end(text, countable_and),
            State::Typedef => self.typedef(text, countable_and),
            State::GroupedArgument => self.read_grouped_argument(text, countable_and),
            State::GroupedAssignmentRhs => self.read_grouped_assignment_rhs(text, countable_and),
            State::LambdaHead => self.lambda_head(text, countable_and),
        }
    }

    fn state_global(&mut self, text: &str, countable_and: bool) {
        match text {
            "&&" => {
                *self.deduction = Deduction::Unknown;
                self.read_reference(countable_and);
            }
            "typedef" => {
                *self.typedef_and_count = 0;
                self.set_state(State::Typedef, Events::All);
            }
            "(" if self.recognize_references => {
                *self.type_before_paren = is_reference_type_keyword(self.last);
            }
            "[" if self.recognize_references && is_lambda_before(self.last) => {
                self.start_lambda();
            }
            _ => {}
        }
    }

    fn read_reference(&mut self, countable_and: bool) {
        self.set_state(State::RValueRef, Events::Reference);
        if !countable_and {
            return;
        }
        let previous_text = self.last;
        if *self.deduction == Deduction::Unknown {
            *self.deduction = Deduction::True;
            if matches!(self.before_last, "return" | "=" | "(")
                || (!previous_text.is_empty() && previous_text.bytes().all(|b| b.is_ascii_digit()))
            {
                *self.deduction = Deduction::PossibleCall;
            }
        }
        if *self.deduction != Deduction::False
            && (is_label_address_prefix(previous_text)
                || previous_text == "operator" && self.recognize_references)
        {
            *self.deduction = Deduction::NonLogicalAnd;
        }
        if !self.recognize_references || matches!(previous_text, "operator" | ",") {
            return;
        }
        if previous_text == "(" {
            if *self.type_before_paren {
                self.set_state(State::UnnamedReferenceEnd, Events::All);
            }
        } else if is_reference_type_keyword(previous_text) {
            self.deduct();
            *self.deduction = Deduction::False;
        } else {
            self.set_state(State::ReferenceEnd, Events::All);
        }
    }

    fn read_unnamed_reference_end(&mut self, text: &str, countable_and: bool) {
        if text == ")" {
            self.deduct();
        }
        self.continue_reference(text, countable_and);
    }

    fn read_reference_end(&mut self, text: &str, countable_and: bool) {
        if text == "..." {
            return;
        }
        if is_reference_end(text) && (self.last != "..." || matches!(text, ">" | ",")) {
            self.deduct();
            *self.deduction = Deduction::False;
        } else if self.current_lambda_in_parameter()
            && is_identifier(text)
            && let Some(idx) = *self.current_lambda
        {
            self.headers[idx].references += 1;
        }
        self.continue_reference(text, countable_and);
    }

    fn continue_reference(&mut self, text: &str, countable_and: bool) {
        self.set_state(State::RValueRef, Events::Reference);
        if is_reference_scan_token(text) {
            self.r_value_ref(text, countable_and);
        }
    }

    fn r_value_ref(&mut self, text: &str, countable_and: bool) {
        if text == "&&" {
            self.read_reference(countable_and);
            return;
        }
        if matches!(text, "[" | "(") {
            if text == "(" {
                if *self.deduction == Deduction::PossibleCall && is_identifier(self.last) {
                    self.set_state(State::Global, Events::Idle);
                } else if self.last == "&&"
                    && matches!(*self.deduction, Deduction::True | Deduction::PossibleCall)
                {
                    *self.deduction = Deduction::GroupedOperand;
                } else if *self.deduction == Deduction::GroupedOperand
                    && self.recognize_references
                    && !matches!(self.last, "&&" | "(")
                {
                    self.set_state(State::GroupedArgument, Events::All);
                }
            } else if *self.deduction == Deduction::GroupedOperand && self.recognize_references {
                *self.deduction = Deduction::GroupedSubscript;
            }
            self.state_global(text, countable_and);
            return;
        }
        if text == "=" && self.deduction.truthy() {
            if *self.deduction != Deduction::True && self.has_grouped_assignment() {
                self.set_state(State::GroupedAssignmentRhs, Events::All);
                return;
            }
            self.deduct();
        }
        self.set_state(State::Global, Events::Idle);
    }

    fn has_grouped_assignment(&self) -> bool {
        if *self.deduction == Deduction::GroupedSubscript {
            self.last == "]"
        } else {
            *self.deduction == Deduction::GroupedOperand && self.last != "operator"
        }
    }

    fn read_grouped_argument(&mut self, text: &str, countable_and: bool) {
        if self.last == "(" && is_identifier(text) && !is_parameter_type_keyword(text) {
            return;
        }
        if text != "=" {
            *self.deduction = Deduction::True;
        }
        self.continue_reference(text, countable_and);
    }

    fn read_grouped_assignment_rhs(&mut self, text: &str, countable_and: bool) {
        self.set_state(State::Global, Events::Idle);
        if text == "&&" {
            if countable_and {
                self.deduct();
            }
        } else {
            self.state_global(text, countable_and);
        }
    }

    fn typedef(&mut self, text: &str, countable_and: bool) {
        if countable_and {
            *self.typedef_and_count += 1;
        }
        if text != ";" {
            return;
        }
        *self.adjustment -= *self.typedef_and_count;
        *self.typedef_and_count = 0;
        self.set_state(State::Global, Events::Idle);
    }

    fn start_lambda(&mut self) {
        if self.current_lambda.is_none() {
            self.groups.clear();
            self.groups.push(']');
            let header = LambdaHeader::new(None, self.groups.len());
            self.headers.push(header);
            let idx = self.headers.len() - 1;
            *self.current_lambda = Some(idx);
            self.track_lambda(idx);
        } else if self.current_lambda_in_group() {
            let parent = self.current_lambda.expect("current lambda");
            let header = LambdaHeader::new(Some(parent), self.groups.len());
            self.headers.push(header);
            *self.current_lambda = Some(self.headers.len() - 1);
        }
    }

    fn current_lambda_in_group(&self) -> bool {
        self.current_lambda
            .is_some_and(|index| self.headers[index].in_group(self.groups))
    }

    fn current_lambda_in_parameter(&self) -> bool {
        self.current_lambda
            .is_some_and(|index| self.headers[index].in_parameter(self.groups))
    }

    fn track_lambda(&mut self, index: usize) {
        self.headers[index].resume = Some((*self.state, *self.events));
        let header = &self.headers[index];
        let mut events = Events::All;
        if header.in_group(self.groups) && !header.in_capture_prefix(self.groups) {
            events = match *self.events {
                Events::Idle => Events::LambdaIdle,
                Events::Reference => Events::LambdaScan,
                _ => Events::All,
            };
        }
        self.set_state(State::LambdaHead, events);
    }

    fn lambda_head(&mut self, text: &str, countable_and: bool) {
        let Some(index) = *self.current_lambda else {
            return;
        };
        let (state, events) = self.headers[index]
            .resume
            .unwrap_or((State::Global, Events::All));
        *self.state = state;
        *self.events = events;
        self.advance_lambda(text);
        let header = *self.current_lambda;
        let in_return_type = self
            .current_lambda
            .is_some_and(|index| self.headers[index].in_return_type(self.groups));
        if text == "&&" && in_return_type && countable_and {
            if let Some(current) = *self.current_lambda {
                self.scan_lambda_return_reference(current, text, countable_and);
            }
        } else if self.events.contains(text) {
            self.dispatch(text, countable_and);
        }
        if header.is_some()
            && let Some(current) = *self.current_lambda
        {
            self.track_lambda(current);
        }
    }

    fn advance_lambda(&mut self, text: &str) {
        while let Some(index) = *self.current_lambda {
            let header = &self.headers[index];
            if header.in_group(self.groups)
                && !header.in_capture_prefix(self.groups)
                && !is_lambda_group_token(text)
            {
                return;
            }
            let adjustment = self.headers[index].advance(self.groups, text, self.last);
            let Some(adjustment) = adjustment else {
                return;
            };
            *self.current_lambda = self.headers[index].parent;
            if adjustment > 0 {
                *self.adjustment -= adjustment as i64;
            }
        }
    }

    fn scan_lambda_return_reference(&mut self, index: usize, text: &str, countable_and: bool) {
        if self.headers[index].has_parameter_list {
            self.headers[index].return_reference_pending = true;
            *self.deduction = Deduction::False;
            self.set_state(State::RValueRef, Events::Reference);
        } else {
            self.dispatch(text, countable_and);
            self.headers[index].return_reference_pending = *self.state == State::ReferenceEnd;
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Global,
    RValueRef,
    ReferenceEnd,
    UnnamedReferenceEnd,
    Typedef,
    GroupedArgument,
    GroupedAssignmentRhs,
    LambdaHead,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Events {
    All,
    Idle,
    Reference,
    LambdaIdle,
    LambdaScan,
}

impl Events {
    #[inline]
    fn contains(self, text: &str) -> bool {
        match self {
            Self::All => true,
            Self::Idle => is_idle_token(text),
            Self::Reference => is_reference_scan_token(text),
            Self::LambdaIdle => is_lambda_group_token(text) || is_idle_token(text),
            Self::LambdaScan => is_lambda_group_token(text) || is_reference_scan_token(text),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Deduction {
    Unknown,
    True,
    False,
    PossibleCall,
    NonLogicalAnd,
    GroupedOperand,
    GroupedSubscript,
}

impl Deduction {
    fn truthy(self) -> bool {
        !matches!(self, Self::Unknown | Self::False)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Capture,
    Parameters,
    Template,
    AfterParameters,
    ReturnType,
    Requires,
    RequiresExpression,
}

struct LambdaHeader {
    parent: Option<usize>,
    resume: Option<(State, Events)>,
    references: usize,
    return_reference_pending: bool,
    has_parameter_list: bool,
    capture_has_initializer: bool,
    section: Section,
    outer_depth: usize,
}

impl LambdaHeader {
    fn new(parent: Option<usize>, groups_len: usize) -> Self {
        Self {
            parent,
            resume: None,
            references: 0,
            return_reference_pending: false,
            has_parameter_list: false,
            capture_has_initializer: false,
            section: Section::Capture,
            outer_depth: groups_len - 1,
        }
    }

    fn in_group(&self, groups: &[char]) -> bool {
        groups.len() > self.outer_depth
    }

    fn in_parameter(&self, groups: &[char]) -> bool {
        self.section == Section::Parameters && groups.len() == self.outer_depth + 1
    }

    fn in_return_type(&self, groups: &[char]) -> bool {
        self.section == Section::ReturnType && !self.in_group(groups)
    }

    fn in_capture_prefix(&self, groups: &[char]) -> bool {
        self.section == Section::Capture
            && groups.len() == self.outer_depth + 1
            && !self.capture_has_initializer
    }

    fn advance(&mut self, groups: &mut Vec<char>, token: &str, previous: &str) -> Option<usize> {
        if !self.in_group(groups) {
            return self.after_group(groups, token, previous);
        }
        if groups
            .last()
            .is_some_and(|close| token.len() == 1 && token.as_bytes()[0] == *close as u8)
        {
            groups.pop();
            if self.section == Section::Parameters && !self.in_group(groups) {
                self.section = Section::AfterParameters;
            }
            return None;
        }
        let at_outer_group = groups.len() == self.outer_depth + 1;
        if self.in_capture_prefix(groups) {
            if token == "=" {
                self.capture_has_initializer = true;
            } else if token == "@"
                || (is_identifier(token)
                    && (is_identifier(previous) || matches!(previous, ")" | "]" | "}")))
            {
                return Some(0);
            }
        }
        if matches!(token, ")" | "]" | "}") || (self.section == Section::Parameters && token == "=")
        {
            return Some(0);
        }
        if at_outer_group && token == ";" && groups.last() != Some(&'}') {
            return Some(0);
        }
        if self.section == Section::Capture && token == "[" && previous == "[" && at_outer_group {
            return Some(0);
        }
        if let Some(close) = group_close(token)
            && (token != "<"
                || groups.last() == Some(&'>')
                || (self.section == Section::Parameters && at_outer_group))
        {
            groups.push(close);
        }
        None
    }

    fn after_group(
        &mut self,
        groups: &mut Vec<char>,
        token: &str,
        previous: &str,
    ) -> Option<usize> {
        if !matches!(self.section, Section::Capture | Section::Template) {
            return self.after_parameters(groups, token, previous);
        }
        if token == "(" || (token == "<" && self.section == Section::Capture) {
            self.has_parameter_list = token == "(";
            self.section = if token == "(" {
                Section::Parameters
            } else {
                Section::Template
            };
            groups.push(if token == "(" { ')' } else { '>' });
            return None;
        }
        if token == "->" || is_modifier(token) {
            self.section = Section::AfterParameters;
            return self.after_parameters(groups, token, previous);
        }
        Some(0)
    }

    fn after_parameters(
        &mut self,
        groups: &mut Vec<char>,
        token: &str,
        previous: &str,
    ) -> Option<usize> {
        if token == "requires" && !self.has_parameter_list {
            return Some(0);
        }
        if self.return_reference_pending {
            self.return_reference_pending = false;
            if matches!(token, "{" | "requires") {
                self.references += 1;
            } else if !self.has_parameter_list {
                return Some(0);
            }
        }
        match token {
            "{" => {
                if self.section == Section::Requires && previous == "requires" {
                    return Some(0);
                }
                if self.section != Section::RequiresExpression {
                    return Some(self.references);
                }
                self.section = Section::Requires;
                groups.push('}');
            }
            "(" if previous == "noexcept" => groups.push(')'),
            "->" if self.section == Section::AfterParameters => {
                self.section = Section::ReturnType;
            }
            "requires" => {
                self.section = if self.section == Section::Requires {
                    Section::RequiresExpression
                } else {
                    Section::Requires
                };
            }
            _ if matches!(
                self.section,
                Section::ReturnType | Section::Requires | Section::RequiresExpression
            ) =>
            {
                if let Some(close) = group_close(token) {
                    groups.push(close);
                } else if !is_suffix_token(token) && !is_identifier(token) {
                    return Some(0);
                }
            }
            _ if !is_modifier(token) => return Some(0),
            _ => {}
        }
        None
    }
}

#[inline]
fn is_idle_token(text: &str) -> bool {
    matches!(text, "&&" | "typedef" | "(" | "[")
}

#[inline]
fn is_reference_scan_token(text: &str) -> bool {
    matches!(text, "=" | ";" | "{" | "}" | ")" | "&&" | "[" | "(")
}

#[inline]
fn is_lambda_group_token(text: &str) -> bool {
    matches!(
        text,
        "[" | "]" | "(" | ")" | "{" | "}" | "<" | ">" | ";" | "="
    )
}

fn is_lambda_before(text: &str) -> bool {
    matches!(
        text,
        "=" | "(" | "return" | "co_return" | "?" | "&&" | "||" | "!" | "+" | "{" | "," | ":"
    )
}

fn is_reference_type_keyword(text: &str) -> bool {
    matches!(
        text,
        "auto"
            | "char"
            | "short"
            | "int"
            | "long"
            | "signed"
            | "unsigned"
            | "float"
            | "double"
            | "const"
            | "volatile"
    )
}

fn is_parameter_type_keyword(text: &str) -> bool {
    is_reference_type_keyword(text)
        || matches!(
            text,
            "bool" | "wchar_t" | "char8_t" | "char16_t" | "char32_t"
        )
}

fn is_reference_end(text: &str) -> bool {
    matches!(text, ">" | ")" | "," | ";")
}

fn is_label_address_prefix(text: &str) -> bool {
    matches!(
        text,
        "(" | "==" | "!=" | "not_eq" | "!" | "not" | "sizeof" | "__extension__"
    )
}

fn is_modifier(text: &str) -> bool {
    matches!(
        text,
        "mutable" | "consteval" | "constexpr" | "noexcept" | "static"
    )
}

fn is_suffix_token(text: &str) -> bool {
    matches!(text, "::" | "*" | "&" | "&&" | "||" | "!" | "...")
}

fn group_close(text: &str) -> Option<char> {
    match text {
        "[" => Some(']'),
        "(" => Some(')'),
        "{" => Some('}'),
        "<" => Some('>'),
        _ => None,
    }
}

fn is_identifier(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && chars.all(|c| c.is_alphanumeric() || c == '_')
}
