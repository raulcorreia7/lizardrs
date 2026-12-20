use crate::core::model::{FileInfo, FunctionInfo};
use crate::core::token_meta::{SoftKeyword, SourceToken, TokenKind};
use crate::lex::{Token, is_grouped_type_argument_token};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Narrow token interception hook breaking circular dependencies between `L2a context`,
/// `L2b ext`, and `L2c lang`.
pub trait TokenHook: Send + Sync {
    fn name(&self) -> &str {
        ""
    }

    fn ordering_index(&self) -> usize {
        100
    }

    fn process_token(&self, token: Token, _context: &mut AnalysisContext) -> Option<Token> {
        Some(token)
    }
}

pub(crate) fn fold_wrapped_type_argument(token: &str) -> (String, i64) {
    let lines: Vec<&str> = token
        .split('\n')
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    if lines.is_empty() {
        return (token.to_owned(), 0);
    }
    let mut out = String::with_capacity(token.len());
    out.push_str(lines[0]);
    for pair in lines.windows(2) {
        let prev = pair[0];
        let next = pair[1];
        if !(prev.ends_with('<') || next.starts_with('>')) {
            out.push(' ');
        }
        out.push_str(next);
    }
    (out, (lines.len() - 1) as i64)
}

fn ends_a_number(token: &str) -> bool {
    token
        .chars()
        .next()
        .is_some_and(|character| character.is_ascii_digit())
        && token
            .chars()
            .all(|character| character.is_ascii_digit() || character == '_')
}

#[derive(Clone, Debug)]
pub enum Nesting {
    Bare,
    Namespace(String),
    Function(String),
}

impl Nesting {
    fn name_in_space(&self) -> String {
        match self {
            Self::Bare => String::new(),
            Self::Function(name) => format!("{name}."),
            Self::Namespace(name) if name.is_empty() => String::new(),
            Self::Namespace(name) => format!("{name}::"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ConditionSet {
    static_items: &'static [&'static str],
    removed_mask: u64,
    extra: Vec<String>,
    first_byte_mask: [u64; 4],
    case_insensitive_mask: [u64; 4],
}

impl ConditionSet {
    pub fn from_static(items: &'static [&'static str]) -> Self {
        let mut set = Self {
            static_items: items,
            removed_mask: 0,
            extra: Vec::new(),
            first_byte_mask: [0; 4],
            case_insensitive_mask: [0; 4],
        };
        for item in items {
            set.mark_first_byte(item);
        }
        set
    }

    #[inline]
    fn mark_first_byte(&mut self, item: &str) {
        if let Some(&b) = item.as_bytes().first() {
            self.first_byte_mask[(b >> 6) as usize] |= 1u64 << (b & 63);
            let lo = b.to_ascii_lowercase();
            let hi = b.to_ascii_uppercase();
            self.case_insensitive_mask[(lo >> 6) as usize] |= 1u64 << (lo & 63);
            self.case_insensitive_mask[(hi >> 6) as usize] |= 1u64 << (hi & 63);
        }
    }

    #[inline]
    pub fn contains(&self, text: &str) -> bool {
        let Some(&b) = text.as_bytes().first() else {
            return false;
        };
        if (self.first_byte_mask[(b >> 6) as usize] & (1u64 << (b & 63))) == 0 {
            return false;
        }
        if self.removed_mask == 0 {
            if self.static_items.contains(&text) {
                return true;
            }
        } else {
            for (idx, item) in self.static_items.iter().enumerate() {
                if (idx >= 64 || (self.removed_mask & (1u64 << idx)) == 0) && *item == text {
                    return true;
                }
            }
        }
        self.extra.iter().any(|s| s == text)
    }

    #[inline]
    pub fn contains_ignore_ascii_case(&self, text: &str) -> bool {
        let Some(&b) = text.as_bytes().first() else {
            return false;
        };
        if (self.case_insensitive_mask[(b >> 6) as usize] & (1u64 << (b & 63))) == 0 {
            return false;
        }
        for (idx, item) in self.static_items.iter().enumerate() {
            if (idx >= 64 || (self.removed_mask & (1u64 << idx)) == 0)
                && item.eq_ignore_ascii_case(text)
            {
                return true;
            }
        }
        self.extra.iter().any(|c| c.eq_ignore_ascii_case(text))
    }

    pub fn insert(&mut self, item: String) -> bool {
        if self.contains(&item) {
            return false;
        }
        if let Some(idx) = self.static_items.iter().position(|s| *s == item)
            && idx < 64
        {
            self.removed_mask &= !(1u64 << idx);
            return true;
        }
        self.mark_first_byte(&item);
        self.extra.push(item);
        true
    }

    pub fn remove(&mut self, item: &str) -> bool {
        let mut removed = false;
        for (idx, static_item) in self.static_items.iter().enumerate() {
            if *static_item == item && idx < 64 && (self.removed_mask & (1u64 << idx)) == 0 {
                self.removed_mask |= 1u64 << idx;
                removed = true;
            }
        }
        let before = self.extra.len();
        self.extra.retain(|s| s != item);
        removed || self.extra.len() != before
    }
}

pub struct AnalysisContext {
    pub fileinfo: FileInfo,
    pub current_line: i64,
    pub forgive: bool,
    pub forgive_global: bool,
    pub forgive_waiting: Option<bool>,
    pub newline: bool,
    pub global_pseudo_function: FunctionInfo,
    pub current_function: FunctionInfo,
    pub(crate) pending_function: bool,
    pub stacked_functions: Vec<FunctionInfo>,
    pub nesting_stack: Vec<Nesting>,
    pub conditions: ConditionSet,
    pub conditions_case_insensitive: bool,
    pub extension_counters: BTreeMap<String, i64>,
    pub extension_text: BTreeMap<String, String>,
    pub extension_lists: BTreeMap<String, Vec<String>>,
    pub language_names: Vec<String>,
    pub generated_code: bool,
    pub hooks: Vec<Arc<dyn TokenHook>>,
    pub record_tokens: bool,
    pub source_tokens: Vec<SourceToken>,
    pub component_lines: Option<BTreeSet<i64>>,
    pub discard_unclosed_function: bool,
    pub current_indent: usize,
}

impl AnalysisContext {
    pub fn new(
        filename: &str,
        language_names: &[&str],
        conditions: &'static [&'static str],
    ) -> Self {
        let shared_name: Arc<str> = Arc::from(filename);
        let global = FunctionInfo::new("*global*", Arc::clone(&shared_name), 0);
        Self {
            fileinfo: FileInfo::new(shared_name, 0),
            current_line: 1,
            forgive: false,
            forgive_global: false,
            forgive_waiting: None,
            newline: true,
            global_pseudo_function: global.clone(),
            current_function: global,
            pending_function: false,
            stacked_functions: Vec::new(),
            nesting_stack: Vec::new(),
            conditions: ConditionSet::from_static(conditions),
            conditions_case_insensitive: false,
            extension_counters: BTreeMap::new(),
            extension_text: BTreeMap::new(),
            extension_lists: BTreeMap::new(),
            language_names: language_names
                .iter()
                .map(|name| (*name).to_owned())
                .collect(),
            generated_code: false,
            hooks: Vec::new(),
            record_tokens: false,
            source_tokens: Vec::new(),
            component_lines: None,
            discard_unclosed_function: false,
            current_indent: 0,
        }
    }

    pub fn has_hook(&self, name: &str) -> bool {
        self.hooks
            .iter()
            .any(|hook| hook.name().eq_ignore_ascii_case(name))
    }

    pub fn process_token(&mut self, token: Token) -> Option<Token> {
        if self.generated_code {
            return None;
        }
        if self.process_preprocessor(&token) {
            return None;
        }
        let hooks = std::mem::take(&mut self.hooks);
        let mut current = Some(token);
        for hook in hooks.iter().filter(|hook| hook.ordering_index() < 5) {
            current = current.and_then(|token| hook.process_token(token, self));
            if current.is_none() {
                break;
            }
        }
        let mut result = current.and_then(|token| self.core_token(token));
        for hook in hooks.iter().filter(|hook| hook.ordering_index() >= 5) {
            result = result.and_then(|token| hook.process_token(token, self));
            if result.is_none() {
                break;
            }
        }
        self.hooks = hooks;
        result
    }

    #[inline]
    pub fn process_newline_direct(&mut self) {
        if !self.generated_code {
            self.consume_newline();
        }
    }

    #[inline]
    pub fn process_comment_direct(&mut self, text: &str) {
        if self.generated_code {
            return;
        }
        let bytes = text.as_bytes();
        // Fast SWAR byte prefilter: 99%+ of comments contain neither 'z' ("lizard") nor 'G' ("GENERATED").
        if (crate::lex::scan::has_byte(bytes, b'z') && text.contains("lizard"))
            || (crate::lex::scan::has_byte(bytes, b'G') && text.contains("GENERATED"))
        {
            self.handle_comment(text);
            if self.generated_code {
                return;
            }
        }
        if crate::lex::scan::has_byte(bytes, b'\n') {
            let extra_lines = text.lines().count().saturating_sub(1) as i64;
            if extra_lines > 0 {
                self.current_line += extra_lines;
                self.newline = true;
            }
        }
    }

    #[inline]
    pub fn process_code_direct_flagged(
        &mut self,
        text: &str,
        may_have_newlines: bool,
        skip_condition: bool,
    ) -> bool {
        if self.generated_code {
            return false;
        }
        if may_have_newlines && crate::lex::scan::has_byte(text.as_bytes(), b'\n') {
            let newlines = crate::lex::scan::count_newlines(text.as_bytes()) as i64;
            if is_grouped_type_argument_token(text) {
                let (folded, continuation_lines) = fold_wrapped_type_argument(text);
                self.current_line += newlines;
                let count = continuation_lines + i64::from(self.newline);
                self.add_nloc(count);
                self.newline = false;
                self.fileinfo.token_count += 1;
                self.current_function.token_count += 1;
                if !skip_condition && self.conditions.contains(&folded) {
                    self.add_condition(1);
                }
                return true;
            }
            self.current_line += newlines;
            let count = newlines + i64::from(self.newline);
            self.add_nloc(count);
            self.newline = false;
        } else if self.newline {
            self.add_nloc(1);
            self.newline = false;
        }
        if self.current_function.name == "(component)"
            && let Some(lines) = &mut self.component_lines
        {
            lines.insert(self.current_line);
        }
        self.fileinfo.token_count += 1;
        self.current_function.token_count += 1;
        if !skip_condition && self.conditions.contains(text) {
            self.add_condition(1);
        }
        true
    }

    #[inline]
    pub fn process_code_direct<'a>(
        &mut self,
        text: &'a str,
        may_have_newlines: bool,
    ) -> Option<Cow<'a, str>> {
        if self.generated_code {
            return None;
        }
        if may_have_newlines && crate::lex::scan::has_byte(text.as_bytes(), b'\n') {
            let newlines = crate::lex::scan::count_newlines(text.as_bytes()) as i64;
            if is_grouped_type_argument_token(text) {
                let (folded, continuation_lines) = fold_wrapped_type_argument(text);
                self.current_line += newlines;
                let count = continuation_lines + i64::from(self.newline);
                self.add_nloc(count);
                self.newline = false;
                self.fileinfo.token_count += 1;
                self.current_function.token_count += 1;
                if self.conditions.contains(&folded) {
                    self.add_condition(1);
                }
                return Some(Cow::Owned(folded));
            }
            self.current_line += newlines;
            let count = newlines + i64::from(self.newline);
            self.add_nloc(count);
            self.newline = false;
        } else if self.newline {
            self.add_nloc(1);
            self.newline = false;
        }
        self.fileinfo.token_count += 1;
        self.current_function.token_count += 1;
        if self.conditions.contains(text) {
            self.add_condition(1);
        }
        Some(Cow::Borrowed(text))
    }

    pub fn process_token_ref<'a>(&mut self, token: &'a Token) -> Option<Cow<'a, Token>> {
        if self.hooks.is_empty() {
            if self.generated_code {
                return None;
            }
            if self.process_preprocessor(token) {
                return None;
            }
            if token.text.contains('\n') && is_grouped_type_argument_token(&token.text) {
                return self.core_token(token.clone()).map(Cow::Owned);
            }
            return self.core_token_ref(token).then_some(Cow::Borrowed(token));
        }
        self.process_token(token.clone()).map(Cow::Owned)
    }

    fn process_preprocessor(&mut self, token: &Token) -> bool {
        if token.kind != TokenKind::Preprocessor {
            return false;
        }
        let name = token
            .text
            .trim_start_matches('#')
            .trim_start()
            .split(|character: char| !character.is_alphanumeric() && character != '_')
            .next()
            .unwrap_or("");
        if matches!(name, "if" | "ifdef" | "elif") {
            self.add_condition(1);
        }
        true
    }

    pub fn record_implied_semicolon(&mut self) {
        if !self.record_tokens {
            return;
        }
        let token = SourceToken {
            text: ";".to_owned(),
            line: self.current_line,
            member_name: false,
            soft_keyword: SoftKeyword::None,
            optional: false,
            ignored_condition: false,
            indent: self.current_indent,
            space_before: false,
            formal_end: false,
            jsx_markup: false,
            jsx_child_brace: false,
            jsx_attribute_end: false,
        };
        self.source_tokens.push(token.clone());
        self.current_function.tokens.push(token);
    }

    pub fn mark_formal_end(&mut self) {
        if let Some(token) = self.current_function.tokens.last_mut()
            && token.text == ")"
        {
            token.formal_end = true;
        }
    }

    fn core_token(&mut self, mut token: Token) -> Option<Token> {
        if token.text.contains('\n') && is_grouped_type_argument_token(&token.text) {
            let newlines = token.newline_count();
            let (folded, continuation_lines) = fold_wrapped_type_argument(&token.text);
            token.text = folded;
            self.current_line += newlines;
            let count = continuation_lines + i64::from(self.newline);
            self.add_nloc(count);
            self.newline = false;
            return self.finish_code_token(&token).then_some(token);
        }
        self.core_token_ref(&token).then_some(token)
    }

    fn core_token_ref(&mut self, token: &Token) -> bool {
        if token.is_comment() {
            self.handle_comment(&token.text);
            if self.generated_code {
                return false;
            }
            for _ in token.text.lines().skip(1) {
                self.consume_newline();
            }
            return false;
        }
        if token.is_whitespace() {
            return false;
        }
        if token.is_newline() {
            self.consume_newline();
            return false;
        }

        if !token.interpolation_tokens.is_empty() {
            self.count_interpolation_conditions(&token.interpolation_tokens);
        }
        let newlines = token.newline_count();
        self.current_line += newlines;
        let count = if newlines > 0 && is_grouped_type_argument_token(&token.text) {
            let (_, continuation_lines) = fold_wrapped_type_argument(&token.text);
            continuation_lines + i64::from(self.newline)
        } else {
            newlines + i64::from(self.newline)
        };
        self.add_nloc(count);
        self.newline = false;
        self.finish_code_token(token)
    }

    fn finish_code_token(&mut self, token: &Token) -> bool {
        if self.current_function.name == "(component)"
            && let Some(lines) = &mut self.component_lines
        {
            lines.insert(self.current_line);
        }
        self.fileinfo.token_count += 1;
        self.current_function.token_count += 1;
        if token.kind != TokenKind::JsxMarkup
            && self.is_condition(token)
            && !token.member_name
            && !token.optional
            && !token.ignored_condition
        {
            self.add_condition(1);
        }
        if self.record_tokens {
            let source_token = SourceToken {
                text: token.text.clone(),
                line: self.current_line,
                member_name: token.member_name,
                soft_keyword: token.soft_keyword,
                optional: token.optional,
                ignored_condition: token.ignored_condition,
                indent: self.current_indent,
                space_before: token.space_before,
                formal_end: false,
                jsx_markup: token.kind == TokenKind::JsxMarkup,
                jsx_child_brace: matches!(
                    token.kind,
                    TokenKind::JsxChildBrace | TokenKind::JsxChildBraceClose
                ),
                jsx_attribute_end: token.kind == TokenKind::JsxAttributeEnd,
            };
            self.source_tokens.push(source_token.clone());
            self.current_function.tokens.push(source_token);
        }
        true
    }

    #[inline]
    fn is_condition(&self, token: &Token) -> bool {
        if self.conditions.contains(&token.text) {
            return true;
        }
        self.conditions_case_insensitive && self.conditions.contains_ignore_ascii_case(&token.text)
    }

    fn count_interpolation_conditions(&mut self, tokens: &[Token]) {
        let mut earlier = None;
        let mut previous = None;
        for token in tokens {
            if !token.interpolation_tokens.is_empty() {
                self.count_interpolation_conditions(&token.interpolation_tokens);
            }
            if token.is_newline() {
                if previous == Some(".") && earlier.is_some_and(ends_a_number) {
                    previous = Some("\n");
                }
                continue;
            }
            if token.is_whitespace() || token.is_comment() {
                continue;
            }
            let member_access = matches!(previous, Some(".") | Some("?."));
            let alphabetic = token
                .text
                .chars()
                .next()
                .is_some_and(|character| character.is_alphabetic());
            if self.is_condition(token)
                && !(member_access && alphabetic)
                && !token.member_name
                && !token.optional
                && !token.ignored_condition
            {
                self.add_condition(1);
            }
            earlier = previous;
            previous = Some(token.text.as_str());
        }
    }

    fn consume_newline(&mut self) {
        self.current_line += 1;
        self.newline = true;
    }

    fn handle_comment(&mut self, comment: &str) {
        let stripped = comment.trim();
        let body = stripped
            .strip_prefix("//")
            .or_else(|| stripped.strip_prefix("/*"))
            .unwrap_or(stripped)
            .trim();
        let body = if self.language_names.iter().any(|name| name == "perl") {
            body.trim_start_matches('#').trim_start()
        } else {
            body
        };
        let directive = body.strip_prefix('#').unwrap_or(body).trim_start();
        if directive.starts_with("lizard forgive global") {
            self.forgive_global = true;
        } else if directive.starts_with("lizard forgives(") {
            if let Some(start) = directive.find('(')
                && let Some(end) = directive[start..].find(')')
            {
                let metrics = &directive[start + 1..start + end];
                self.current_function.forgiven_metrics.extend(
                    metrics
                        .split(',')
                        .map(str::trim)
                        .filter(|metric| !metric.is_empty())
                        .map(str::to_owned),
                );
            }
        } else if directive.starts_with("lizard forgive") {
            self.forgive = true;
        }
        if comment.contains("GENERATED CODE") {
            self.generated_code = true;
        }
    }

    pub fn add_nloc(&mut self, count: i64) {
        self.fileinfo.nloc += count;
        self.current_function.nloc += count;
        self.current_function.end_line = self.current_line;
        self.newline = count > 0;
    }

    pub fn with_namespace(&self, name: &str) -> String {
        let mut names = vec![name.to_owned()];
        for nesting in self.nesting_stack.iter().rev() {
            names.push(nesting.name_in_space());
            if matches!(nesting, Nesting::Function(_)) {
                break;
            }
        }
        names.reverse();
        names.concat()
    }

    pub fn add_bare_nesting(&mut self) {
        if self.pending_function {
            let name = self.current_function.name.clone();
            self.nesting_stack.push(Nesting::Function(name));
            self.pending_function = false;
        } else {
            self.nesting_stack.push(Nesting::Bare);
        }
    }

    pub fn try_new_function(&mut self, name: &str) {
        self.forgive_waiting = Some(self.forgive);
        if self.current_function.name == "*global*" {
            self.global_pseudo_function.nloc = self.current_function.nloc;
            self.global_pseudo_function.token_count = self.current_function.token_count;
            self.global_pseudo_function.cyclomatic_complexity =
                self.current_function.cyclomatic_complexity;
            self.global_pseudo_function.end_line = self.current_function.end_line;
            self.global_pseudo_function.nesting_depth = self.current_function.nesting_depth;
            self.global_pseudo_function.max_nesting_depth = self.current_function.max_nesting_depth;
            self.global_pseudo_function.max_nested_structures =
                self.current_function.max_nested_structures;
            if !self.current_function.tokens.is_empty() {
                self.global_pseudo_function.tokens =
                    std::mem::take(&mut self.current_function.tokens);
            }
            if !self.current_function.extra.is_empty() {
                self.global_pseudo_function.extra =
                    std::mem::take(&mut self.current_function.extra);
            }
        }
        let top_nesting_level = self.nesting_stack.len() as i64;
        self.current_function
            .reset_in_place(self.current_line, top_nesting_level);
        if self.nesting_stack.is_empty() {
            self.current_function.name.push_str(name);
        } else {
            let mut start = 0;
            for (idx, nesting) in self.nesting_stack.iter().enumerate().rev() {
                if matches!(nesting, Nesting::Function(_)) {
                    start = idx;
                    break;
                }
            }
            for nesting in &self.nesting_stack[start..] {
                match nesting {
                    Nesting::Bare => {}
                    Nesting::Function(n) => {
                        self.current_function.name.push_str(n);
                        self.current_function.name.push('.');
                    }
                    Nesting::Namespace(n) if n.is_empty() => {}
                    Nesting::Namespace(n) => {
                        self.current_function.name.push_str(n);
                        self.current_function.name.push_str("::");
                    }
                }
            }
            self.current_function.name.push_str(name);
        }
        self.current_function
            .long_name
            .push_str(&self.current_function.name);
    }

    pub fn confirm_new_function(&mut self) {
        self.current_function.cyclomatic_complexity = 1;
        self.pending_function = true;
    }

    pub fn push_new_function(&mut self, name: &str) {
        let enclosing_is_defined =
            self.current_function.name != "*global*" && self.current_function.name != "(component)";
        let placeholder =
            FunctionInfo::new("", Arc::clone(&self.fileinfo.filename), self.current_line);
        let enclosing = std::mem::replace(&mut self.current_function, placeholder);
        if enclosing.name == "*global*" {
            self.global_pseudo_function = enclosing.clone();
        }
        self.stacked_functions.push(enclosing);
        self.try_new_function(name);
        self.confirm_new_function();
        self.current_function.defined_in_function = enclosing_is_defined;
    }

    pub fn add_namespace(&mut self, name: &str) {
        self.nesting_stack.push(Nesting::Namespace(name.to_owned()));
    }

    pub fn start_function(&mut self, name: &str) {
        let qualified_name = self.with_namespace(name);
        let top_nesting_level = self.nesting_stack.len() as i64;
        self.start_function_named(qualified_name, top_nesting_level);
    }

    pub fn start_function_unqualified(&mut self, name: &str) {
        self.start_function_named(name.to_owned(), 0);
    }

    pub fn replace_function_unqualified(&mut self, name: &str) {
        self.forgive_waiting = Some(self.forgive);
        if self.current_function.name == "*global*" {
            self.global_pseudo_function = self.current_function.clone();
        }
        let mut function =
            FunctionInfo::new(name, self.fileinfo.filename.clone(), self.current_line);
        function.top_nesting_level = 0;
        self.current_function = function;
    }

    fn start_function_named(&mut self, qualified_name: String, top_nesting_level: i64) {
        self.forgive_waiting = Some(self.forgive);
        let enclosing_is_global = matches!(
            self.current_function.name.as_str(),
            "*global*" | "(component)"
        );
        let start_line = self.current_line;
        let filename = self.fileinfo.filename.clone();
        let enclosing = std::mem::replace(
            &mut self.current_function,
            FunctionInfo::new(qualified_name, filename, start_line),
        );
        self.current_function.defined_in_function = !enclosing_is_global;
        self.current_function.top_nesting_level = top_nesting_level;
        self.stacked_functions.push(enclosing);
        let function_name = self.current_function.name.clone();
        self.nesting_stack.push(Nesting::Function(function_name));
    }

    pub fn start_function_with_tokens(&mut self, name: &str, tokens: &[Token], start_line: i64) {
        self.start_function(name);
        self.capture_function_tokens(tokens, start_line);
    }

    pub fn start_function_with_tokens_unqualified(
        &mut self,
        name: &str,
        tokens: &[Token],
        start_line: i64,
    ) {
        self.start_function_unqualified(name);
        self.capture_function_tokens(tokens, start_line);
    }

    fn capture_function_tokens(&mut self, tokens: &[Token], start_line: i64) {
        let mut line = start_line;
        let mut captured = Vec::new();
        for token in tokens {
            if token.is_code() {
                captured.push(SourceToken {
                    text: token.text.clone(),
                    line,
                    member_name: token.member_name,
                    soft_keyword: token.soft_keyword,
                    optional: token.optional,
                    ignored_condition: token.ignored_condition,
                    indent: self.current_indent,
                    space_before: token.space_before,
                    formal_end: false,
                    jsx_markup: token.kind == TokenKind::JsxMarkup,
                    jsx_child_brace: matches!(
                        token.kind,
                        TokenKind::JsxChildBrace | TokenKind::JsxChildBraceClose
                    ),
                    jsx_attribute_end: token.kind == TokenKind::JsxAttributeEnd,
                });
            }
            line += token.newline_count();
        }
        self.current_function.tokens = captured;
    }

    pub fn set_declaration_token_count(&mut self, count: usize) {
        self.current_function.token_count = count as i64;
    }

    pub fn pop_nesting(&mut self) {
        self.pending_function = false;
        let Some(nesting) = self.nesting_stack.pop() else {
            return;
        };
        if !matches!(nesting, Nesting::Function(_)) {
            return;
        }

        let end_line = self.current_function.end_line;
        let enclosing = self
            .stacked_functions
            .pop()
            .unwrap_or_else(|| self.global_pseudo_function.clone());
        let finished = std::mem::replace(&mut self.current_function, enclosing);
        self.current_function.end_line = end_line;
        if !self.forgive && (finished.name != "*global*" || !self.forgive_global) {
            self.fileinfo.function_list.push(finished);
        }
        self.forgive = false;
        self.forgive_waiting = None;
    }

    pub fn add_condition(&mut self, increment: i64) {
        self.current_function.cyclomatic_complexity += increment;
    }

    pub fn add_nd_condition(&mut self, increment: i64) {
        self.current_function.nesting_depth += increment;
        self.current_function.max_nesting_depth = self
            .current_function
            .max_nesting_depth
            .max(self.current_function.nesting_depth);
    }

    pub fn abandon_declaration(&mut self) {
        self.abandon_declaration_begun(true);
    }

    pub fn abandon_declaration_begun(&mut self, begun: bool) {
        let enclosed_by_stack = self
            .stacked_functions
            .iter()
            .any(|function| function.name != "*global*");
        let enclosed_by_nesting = self
            .nesting_stack
            .iter()
            .any(|nesting| matches!(nesting, Nesting::Function(name) if name != "*global*"));
        let enclosed_by_current = !begun && self.current_function.name != "*global*";
        let enclosed = enclosed_by_stack || enclosed_by_nesting || enclosed_by_current;
        if self.forgive_waiting != Some(false) && !enclosed {
            self.forgive = false;
        }
        self.forgive_waiting = None;
    }

    pub fn add_to_function_name(&mut self, suffix: &str) {
        self.current_function.name.push_str(suffix);
        self.current_function.long_name.push_str(suffix);
    }

    pub fn add_to_long_name(&mut self, suffix: &str) {
        self.current_function.add_to_long_name(suffix);
    }

    pub fn parameter(&mut self, token: &str, name: Option<&str>) {
        self.current_function.add_parameter(token, name);
    }

    pub fn parameter_declaration(&mut self, declaration: &str, name: Option<&str>) {
        self.current_function
            .add_parameter_declaration(declaration, name);
    }

    pub fn end_of_function(&mut self) {
        let should_push =
            !self.forgive && (self.current_function.name != "*global*" || !self.forgive_global);
        self.forgive = false;
        self.forgive_waiting = None;
        if let Some(enclosing) = self.stacked_functions.pop() {
            let finished = std::mem::replace(&mut self.current_function, enclosing);
            if should_push {
                self.fileinfo.function_list.push(finished);
            }
        } else if self.current_function.name != "*global*" {
            let finished = std::mem::replace(
                &mut self.current_function,
                self.global_pseudo_function.clone(),
            );
            if should_push {
                self.fileinfo.function_list.push(finished);
            }
        } else if should_push {
            self.fileinfo
                .function_list
                .push(self.current_function.clone());
        }
    }

    pub fn finish(mut self) -> FileInfo {
        if self.current_function.name == "*global*" {
            let global = self.current_function.clone();
            for function in &mut self.fileinfo.function_list {
                if function.name == "*global*" {
                    *function = global.clone();
                }
            }
        }
        if self.current_function.name != "*global*" && !self.discard_unclosed_function {
            let enclosing = self
                .stacked_functions
                .pop()
                .unwrap_or_else(|| self.global_pseudo_function.clone());
            let finished = std::mem::replace(&mut self.current_function, enclosing);
            if !self.forgive {
                self.fileinfo.function_list.push(finished);
            }
        }
        self.fileinfo.tokens = std::mem::take(&mut self.source_tokens);
        self.fileinfo.language_names = self.language_names.clone();
        self.fileinfo
    }
}
