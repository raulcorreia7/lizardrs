use crate::token::Token;

pub struct ReferenceClassifier {
    classifier: Classifier,
    tokens: Vec<(usize, Token)>,
}

impl ReferenceClassifier {
    pub fn new(recognize_references: bool, count_and: bool) -> Self {
        Self {
            classifier: Classifier::new(recognize_references, count_and, 0),
            tokens: Vec::new(),
        }
    }

    pub fn process(&mut self, token: &Token) -> i64 {
        if !token.is_code() {
            return 0;
        }
        let position = self.tokens.len();
        self.tokens.push((position, token.clone()));
        let tokens = std::mem::take(&mut self.tokens);
        let adjustment = self.classifier.process(position, &tokens);
        self.tokens = tokens;
        adjustment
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
    fn contains(self, text: &str) -> bool {
        match self {
            Self::All => true,
            Self::Idle => is_idle_token(text),
            Self::Reference => is_reference_scan_token(text),
            Self::LambdaIdle => is_lambda_group_token(text) || is_idle_token(text),
            Self::LambdaScan => {
                is_lambda_group_token(text) || is_reference_scan_token(text)
            }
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

    fn advance(
        &mut self,
        groups: &mut Vec<char>,
        token: &str,
        previous: &str,
    ) -> Option<usize> {
        if !self.in_group(groups) {
            return self.after_group(groups, token, previous);
        }
        if groups
            .last()
            .is_some_and(|close| token.len() == 1 && token.chars().next() == Some(*close))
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
        if matches!(token, ")" | "]" | "}")
            || (self.section == Section::Parameters && token == "=")
        {
            return Some(0);
        }
        if at_outer_group && token == ";" && groups.last() != Some(&'}') {
            return Some(0);
        }
        if self.section == Section::Capture
            && token == "["
            && previous == "["
            && at_outer_group
        {
            return Some(0);
        }
        if let Some(close) = group_close(token) {
            if token != "<"
                || groups.last() == Some(&'>')
                || (self.section == Section::Parameters && at_outer_group)
            {
                groups.push(close);
            }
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
        if token == "{" {
            if self.section == Section::Requires && previous == "requires" {
                return Some(0);
            }
            if self.section != Section::RequiresExpression {
                return Some(self.references);
            }
            self.section = Section::Requires;
            groups.push('}');
        } else if token == "(" && previous == "noexcept" {
            groups.push(')');
        } else if token == "->" && self.section == Section::AfterParameters {
            self.section = Section::ReturnType;
        } else if token == "requires" {
            self.section = if self.section == Section::Requires {
                Section::RequiresExpression
            } else {
                Section::Requires
            };
        } else if matches!(
            self.section,
            Section::ReturnType | Section::Requires | Section::RequiresExpression
        ) {
            if let Some(close) = group_close(token) {
                groups.push(close);
            } else if !is_suffix_token(token) && !is_identifier(token) {
                return Some(0);
            }
        } else if !is_modifier(token) {
            return Some(0);
        }
        None
    }
}

struct Classifier {
    recognize_references: bool,
    count_and: bool,
    state: State,
    events: Events,
    deduction: Deduction,
    before_last: Option<usize>,
    last: Option<usize>,
    type_before_paren: bool,
    typedef_start: Option<usize>,
    headers: Vec<LambdaHeader>,
    groups: Vec<char>,
    current_lambda: Option<usize>,
    adjustments: Vec<i64>,
}

impl Classifier {
    fn new(recognize_references: bool, count_and: bool, len: usize) -> Self {
        Self {
            recognize_references,
            count_and,
            state: State::Global,
            events: Events::Idle,
            deduction: Deduction::Unknown,
            before_last: None,
            last: None,
            type_before_paren: false,
            typedef_start: None,
            headers: Vec::new(),
            groups: Vec::new(),
            current_lambda: None,
            adjustments: vec![0; len],
        }
    }

    fn process(&mut self, position: usize, tokens: &[(usize, Token)]) -> i64 {
        self.adjustments.resize(position + 1, 0);
        if self.events.contains(&tokens[position].1.text) {
            self.dispatch(position, tokens);
        }
        self.before_last = self.last;
        self.last = Some(position);
        let adjustment = self.adjustments[position];
        self.adjustments[position] = 0;
        adjustment
    }

    fn dispatch(&mut self, position: usize, tokens: &[(usize, Token)]) {
        match self.state {
            State::Global => self.state_global(position, tokens),
            State::RValueRef => self.r_value_ref(position, tokens),
            State::ReferenceEnd => self.read_reference_end(position, tokens),
            State::UnnamedReferenceEnd => self.read_unnamed_reference_end(position, tokens),
            State::Typedef => self.typedef(position, tokens),
            State::GroupedArgument => self.read_grouped_argument(position, tokens),
            State::GroupedAssignmentRhs => self.read_grouped_assignment_rhs(position, tokens),
            State::LambdaHead => self.lambda_head(position, tokens),
        }
    }

    fn set_state(&mut self, state: State, events: Events) {
        self.state = state;
        self.events = events;
    }

    fn text_at<'a>(tokens: &'a [(usize, Token)], index: Option<usize>) -> &'a str {
        index.map_or("", |index| tokens[index].1.text.as_str())
    }

    fn last_text<'a>(&self, tokens: &'a [(usize, Token)]) -> &'a str {
        Self::text_at(tokens, self.last)
    }

    fn before_last_text<'a>(&self, tokens: &'a [(usize, Token)]) -> &'a str {
        Self::text_at(tokens, self.before_last)
    }

    fn counts_and(&self, tokens: &[(usize, Token)], position: usize) -> bool {
        let token = &tokens[position].1;
        self.count_and && token.text == "&&" && !token.ignored_condition && !token.member_name
    }

    fn deduct(&mut self, position: usize) {
        self.adjustments[position] -= 1;
    }

    fn state_global(&mut self, position: usize, tokens: &[(usize, Token)]) {
        let text = tokens[position].1.text.as_str();
        match text {
            "&&" => {
                self.deduction = Deduction::Unknown;
                self.read_reference(position, tokens);
            }
            "typedef" => {
                self.typedef_start = Some(position);
                self.set_state(State::Typedef, Events::All);
            }
            "(" if self.recognize_references => {
                self.type_before_paren =
                    is_reference_type_keyword(self.last_text(tokens));
            }
            "[" if self.recognize_references
                && is_lambda_before(self.last_text(tokens)) =>
            {
                self.start_lambda();
            }
            _ => {}
        }
    }

    fn read_reference(&mut self, position: usize, tokens: &[(usize, Token)]) {
        self.set_state(State::RValueRef, Events::Reference);
        if !self.counts_and(tokens, position) {
            return;
        }
        let previous = self.last;
        let previous_text = Self::text_at(tokens, previous);
        if self.deduction == Deduction::Unknown {
            self.deduction = Deduction::True;
            if matches!(self.before_last_text(tokens), "return" | "=" | "(")
                || previous_text.chars().all(|character| character.is_ascii_digit())
                    && !previous_text.is_empty()
            {
                self.deduction = Deduction::PossibleCall;
            }
        }
        if self.deduction != Deduction::False
            && (is_label_address_prefix(previous_text)
                || previous_text == "operator" && self.recognize_references)
        {
            self.deduction = Deduction::NonLogicalAnd;
        }
        if !self.recognize_references || matches!(previous_text, "operator" | ",") {
            return;
        }
        if previous_text == "(" {
            if self.type_before_paren {
                self.set_state(State::UnnamedReferenceEnd, Events::All);
            }
        } else if is_reference_type_keyword(previous_text) {
            self.deduct(position);
            self.deduction = Deduction::False;
        } else {
            self.set_state(State::ReferenceEnd, Events::All);
        }
    }

    fn read_unnamed_reference_end(&mut self, position: usize, tokens: &[(usize, Token)]) {
        if tokens[position].1.text == ")" {
            self.deduct(position);
        }
        self.continue_reference(position, tokens);
    }

    fn read_reference_end(&mut self, position: usize, tokens: &[(usize, Token)]) {
        let text = tokens[position].1.text.as_str();
        if text == "..." {
            return;
        }
        if is_reference_end(text)
            && (self.last_text(tokens) != "..." || matches!(text, ">" | ","))
        {
            self.deduct(position);
            self.deduction = Deduction::False;
        } else if self.current_lambda_in_parameter() && is_identifier(text) {
            self.add_lambda_reference();
        }
        self.continue_reference(position, tokens);
    }

    fn continue_reference(&mut self, position: usize, tokens: &[(usize, Token)]) {
        self.set_state(State::RValueRef, Events::Reference);
        if is_reference_scan_token(&tokens[position].1.text) {
            self.r_value_ref(position, tokens);
        }
    }

    fn r_value_ref(&mut self, position: usize, tokens: &[(usize, Token)]) {
        let text = tokens[position].1.text.as_str();
        if text == "&&" {
            self.read_reference(position, tokens);
            return;
        }
        if matches!(text, "[" | "(") {
            if text == "(" {
                if self.deduction == Deduction::PossibleCall
                    && is_identifier(self.last_text(tokens))
                {
                    self.set_state(State::Global, Events::Idle);
                } else if self.last_text(tokens) == "&&"
                    && matches!(self.deduction, Deduction::True | Deduction::PossibleCall)
                {
                    self.deduction = Deduction::GroupedOperand;
                } else if self.deduction == Deduction::GroupedOperand
                    && self.recognize_references
                    && !matches!(self.last_text(tokens), "&&" | "(")
                {
                    self.set_state(State::GroupedArgument, Events::All);
                }
            } else if self.deduction == Deduction::GroupedOperand
                && self.recognize_references
            {
                self.deduction = Deduction::GroupedSubscript;
            }
            self.state_global(position, tokens);
            return;
        }
        if text == "=" && self.deduction.truthy() {
            if self.deduction != Deduction::True && self.has_grouped_assignment(tokens) {
                self.set_state(State::GroupedAssignmentRhs, Events::All);
                return;
            }
            self.deduct(position);
        }
        self.set_state(State::Global, Events::Idle);
    }

    fn has_grouped_assignment(&self, tokens: &[(usize, Token)]) -> bool {
        if self.deduction == Deduction::GroupedSubscript {
            self.last_text(tokens) == "]"
        } else {
            self.deduction == Deduction::GroupedOperand
                && self.last_text(tokens) != "operator"
        }
    }

    fn read_grouped_argument(&mut self, position: usize, tokens: &[(usize, Token)]) {
        let text = tokens[position].1.text.as_str();
        if self.last_text(tokens) == "("
            && is_identifier(text)
            && !is_parameter_type_keyword(text)
        {
            return;
        }
        if text != "=" {
            self.deduction = Deduction::True;
        }
        self.continue_reference(position, tokens);
    }

    fn read_grouped_assignment_rhs(&mut self, position: usize, tokens: &[(usize, Token)]) {
        self.set_state(State::Global, Events::Idle);
        if tokens[position].1.text == "&&" {
            if self.counts_and(tokens, position) {
                self.deduct(position);
            }
        } else {
            self.state_global(position, tokens);
        }
    }

    fn typedef(&mut self, position: usize, tokens: &[(usize, Token)]) {
        if tokens[position].1.text != ";" {
            return;
        }
        if let Some(start) = self.typedef_start.take() {
            for index in start..=position {
                if self.counts_and(tokens, index) {
                    self.adjustments[position] -= 1;
                }
            }
        }
        self.set_state(State::Global, Events::Idle);
    }

    fn start_lambda(&mut self) {
        if self.current_lambda.is_none() {
            self.groups.clear();
            self.groups.push(']');
            let header = LambdaHeader::new(None, self.groups.len());
            self.headers.push(header);
            self.current_lambda = Some(self.headers.len() - 1);
            let index = self.current_lambda.expect("new lambda");
            self.track_lambda(index);
        } else if self.current_lambda_in_group() {
            let parent = self.current_lambda.expect("current lambda");
            let header = LambdaHeader::new(Some(parent), self.groups.len());
            self.headers.push(header);
            self.current_lambda = Some(self.headers.len() - 1);
        }
    }

    fn current_lambda_in_group(&self) -> bool {
        self.current_lambda.is_some_and(|index| {
            self.headers[index].in_group(&self.groups)
        })
    }

    fn current_lambda_in_parameter(&self) -> bool {
        self.current_lambda.is_some_and(|index| {
            self.headers[index].in_parameter(&self.groups)
        })
    }

    fn track_lambda(&mut self, index: usize) {
        self.headers[index].resume = Some((self.state, self.events));
        let header = &self.headers[index];
        let mut events = Events::All;
        if header.in_group(&self.groups) && !header.in_capture_prefix(&self.groups) {
            events = match self.events {
                Events::Idle => Events::LambdaIdle,
                Events::Reference => Events::LambdaScan,
                _ => Events::All,
            };
        }
        self.set_state(State::LambdaHead, events);
    }

    fn lambda_head(&mut self, position: usize, tokens: &[(usize, Token)]) {
        let Some(index) = self.current_lambda else {
            return;
        };
        let (state, events) = self.headers[index]
            .resume
            .unwrap_or((State::Global, Events::All));
        self.state = state;
        self.events = events;
        self.advance_lambda(position, tokens);
        let header = self.current_lambda;
        let in_return_type = self.current_lambda.is_some_and(|index| {
            self.headers[index].in_return_type(&self.groups)
        });
        let text = tokens[position].1.text.as_str();
        if text == "&&" && in_return_type && self.counts_and(tokens, position) {
            if let Some(current) = self.current_lambda {
                self.scan_lambda_return_reference(current, position, tokens);
            }
        } else if self.events.contains(text) {
            self.dispatch(position, tokens);
        }
        if header.is_some() && self.current_lambda.is_some() {
            let current = self.current_lambda.expect("current lambda");
            self.track_lambda(current);
        }
    }

    fn advance_lambda(&mut self, position: usize, tokens: &[(usize, Token)]) {
        let text = tokens[position].1.text.as_str();
        while let Some(index) = self.current_lambda {
            let header = &self.headers[index];
            if header.in_group(&self.groups)
                && !header.in_capture_prefix(&self.groups)
                && !is_lambda_group_token(text)
            {
                return;
            }
            let previous = self.last_text(tokens);
            let adjustment = self.headers[index].advance(&mut self.groups, text, previous);
            let Some(adjustment) = adjustment else {
                return;
            };
            self.current_lambda = self.headers[index].parent;
            if adjustment > 0 {
                self.adjustments[position] -= adjustment as i64;
            }
        }
    }

    fn scan_lambda_return_reference(
        &mut self,
        index: usize,
        position: usize,
        tokens: &[(usize, Token)],
    ) {
        if self.headers[index].has_parameter_list {
            self.headers[index].return_reference_pending = true;
            self.deduction = Deduction::False;
            self.set_state(State::RValueRef, Events::Reference);
        } else {
            self.dispatch(position, tokens);
            self.headers[index].return_reference_pending =
                self.state == State::ReferenceEnd;
        }
    }

    fn add_lambda_reference(&mut self) {
        let Some(index) = self.current_lambda else {
            return;
        };
        if self.headers[index].in_parameter(&self.groups) {
            self.headers[index].references += 1;
        }
    }
}

fn group_close(token: &str) -> Option<char> {
    match token {
        "[" => Some(']'),
        "(" => Some(')'),
        "{" => Some('}'),
        "<" => Some('>'),
        _ => None,
    }
}

fn is_idle_token(token: &str) -> bool {
    matches!(token, "&&" | "typedef" | "(" | "[")
}

fn is_reference_scan_token(token: &str) -> bool {
    matches!(token, "=" | ";" | "{" | "}" | ")" | "&&" | "[" | "(")
}

fn is_lambda_group_token(token: &str) -> bool {
    matches!(token, "[" | "]" | "(" | ")" | "{" | "}" | "<" | ">" | ";" | "=")
}

fn is_reference_end(token: &str) -> bool {
    matches!(token, ">" | ")" | "," | ";")
}

fn is_lambda_before(token: &str) -> bool {
    matches!(
        token,
        "=" | "(" | "return" | "co_return" | "?" | "&&" | "||" | "!" | "+" | "{"
            | "," | ":"
    )
}

fn is_label_address_prefix(token: &str) -> bool {
    matches!(
        token,
        "(" | "==" | "!=" | "not_eq" | "!" | "not" | "sizeof" | "__extension__"
    )
}

fn is_reference_type_keyword(token: &str) -> bool {
    matches!(
        token,
        "auto" | "char" | "short" | "int" | "long" | "signed" | "unsigned" | "float"
            | "double" | "const" | "volatile"
    )
}

fn is_parameter_type_keyword(token: &str) -> bool {
    is_reference_type_keyword(token)
        || matches!(token, "bool" | "wchar_t" | "char8_t" | "char16_t" | "char32_t")
}

fn is_modifier(token: &str) -> bool {
    matches!(token, "mutable" | "consteval" | "constexpr" | "noexcept" | "static")
}

fn is_suffix_token(token: &str) -> bool {
    matches!(token, "::" | "*" | "&" | "&&" | "||" | "!" | "...")
}

fn is_identifier(token: &str) -> bool {
    let mut characters = token.chars();
    characters
        .next()
        .is_some_and(|character| character.is_alphabetic() || character == '_')
        && characters.all(|character| character.is_alphanumeric() || character == '_')
}
