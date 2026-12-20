use crate::core::model::{FileInfo, SourceToken};
use crate::domain::context::AnalysisContext;
use crate::domain::ext::{Column, Extension};
use crate::lex::{SoftKeyword, Token};

pub struct NestedStructures;

impl Extension for NestedStructures {
    fn name(&self) -> &str {
        "ns"
    }

    fn needs_tokens(&self) -> bool {
        true
    }

    fn preprocess_tokens(&self, tokens: Vec<Token>, context: &mut AnalysisContext) -> Vec<Token> {
        super::nd::normalize_language_tokens(tokens, context)
    }

    fn process_file(&self, file: &mut FileInfo) {
        let languages = &file.language_names;
        for function in &mut file.function_list {
            function.max_nested_structures = nested_structures(
                &function.tokens,
                languages,
                function.top_nesting_level,
                &function.name,
            );
        }
    }

    fn columns(&self) -> Vec<Column> {
        vec![Column::new("max_nested_structures").caption("  NS  ")]
    }
}

fn nested_structures(
    tokens: &[SourceToken],
    languages: &[String],
    top_nesting_level: i64,
    function_name: &str,
) -> i64 {
    if languages
        .iter()
        .any(|name| matches!(name.as_str(), "python" | "GDScript"))
    {
        return indentation_structures(tokens);
    }
    if has_language(
        languages,
        &["javascript", "js", "typescript", "ts", "jsx", "tsx"],
    ) {
        return js_nested_structures(tokens);
    }
    if has_language(languages, &["groovy"]) {
        return legacy_nested_structures(tokens, languages);
    }
    let unqualified_name = function_name
        .rsplit(['.', ':'])
        .next()
        .unwrap_or(function_name);
    let declaration_header = tokens
        .first()
        .is_some_and(|token| token.text.trim_matches('`') == unqualified_name);
    let mut machine = NsMachine::new(
        NsProfile::for_languages(languages),
        top_nesting_level,
        declaration_header,
    );
    for token in tokens {
        machine.process(token);
    }
    machine.maximum
}

#[derive(Clone, Copy)]
struct NsProfile {
    structures: &'static [&'static str],
    matching: &'static [&'static str],
    reuse_if_for_else: bool,
    semicolon_terminated_branches: bool,
    java_scope: bool,
}

const DEFAULT_NS_PROFILE: NsProfile = NsProfile {
    structures: &[
        "if", "else", "elif", "for", "foreach", "while", "do", "try", "catch", "switch", "finally",
        "except", "with",
    ],
    matching: &["else", "elif", "catch", "finally"],
    reuse_if_for_else: false,
    semicolon_terminated_branches: false,
    java_scope: false,
};

const C_LIKE_NS_PROFILE: NsProfile = NsProfile {
    semicolon_terminated_branches: true,
    ..DEFAULT_NS_PROFILE
};

const JAVA_NS_PROFILE: NsProfile = NsProfile {
    structures: &[
        "if", "else", "for", "while", "do", "try", "catch", "switch", "finally",
    ],
    matching: &["else", "catch", "finally"],
    semicolon_terminated_branches: true,
    java_scope: false,
    ..DEFAULT_NS_PROFILE
};

const PHP_NS_PROFILE: NsProfile = NsProfile {
    structures: &[
        "if", "else", "for", "foreach", "while", "do", "try", "catch", "switch", "finally",
    ],
    matching: &["else", "catch", "finally"],
    semicolon_terminated_branches: true,
    ..DEFAULT_NS_PROFILE
};

const KOTLIN_NS_PROFILE: NsProfile = NsProfile {
    reuse_if_for_else: true,
    ..DEFAULT_NS_PROFILE
};

impl NsProfile {
    fn for_languages(languages: &[String]) -> Self {
        if has_language(languages, &["java"]) {
            JAVA_NS_PROFILE
        } else if has_language(languages, &["php"]) {
            PHP_NS_PROFILE
        } else if has_language(languages, &["kotlin", "scala"]) {
            KOTLIN_NS_PROFILE
        } else if has_language(
            languages,
            &[
                "cpp",
                "c",
                "csharp",
                "dart",
                "objc",
                "objective-c",
                "c++",
                "solidity",
            ],
        ) || has_language(
            languages,
            &["javascript", "js", "typescript", "ts", "jsx", "tsx"],
        ) {
            C_LIKE_NS_PROFILE
        } else {
            DEFAULT_NS_PROFILE
        }
    }

    fn is_structure(&self, text: &str) -> bool {
        self.structures.contains(&text)
    }

    fn is_matching(&self, text: &str) -> bool {
        self.matching.contains(&text)
    }
}

fn has_language(languages: &[String], names: &[&str]) -> bool {
    languages.iter().any(|name| names.contains(&name.as_str()))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NsState {
    Global,
    StructureHead,
    IfExpressionHead,
    AfterElse,
    BlockEnding,
    MemberName,
}

struct NsMachine {
    profile: NsProfile,
    piles: Vec<i64>,
    maximum: i64,
    state: NsState,
    open_ifs: Option<Vec<(usize, i64)>>,
    if_head: bool,
    open_if: bool,
    brackets: usize,
    top_nesting_level: i64,
    declaration_header: bool,
    declaration_angle_depth: usize,
}

impl NsMachine {
    fn new(profile: NsProfile, top_nesting_level: i64, declaration_header: bool) -> Self {
        Self {
            profile,
            piles: vec![0],
            maximum: 0,
            state: NsState::Global,
            open_ifs: profile.semicolon_terminated_branches.then(Vec::new),
            if_head: false,
            open_if: false,
            brackets: 0,
            top_nesting_level,
            declaration_header,
            declaration_angle_depth: 0,
        }
    }

    fn process(&mut self, token: &SourceToken) {
        self.track_declaration(token);
        match self.state {
            NsState::Global => self.global(token),
            NsState::StructureHead => self.structure_head(token),
            NsState::IfExpressionHead => self.if_expression_head(token),
            NsState::AfterElse => self.after_else(token),
            NsState::BlockEnding => self.block_ending(token),
            NsState::MemberName => self.member_name(token),
        }
    }

    fn track_declaration(&mut self, token: &SourceToken) {
        let text = token.text.as_str();
        if matches!(text, "fun" | "function" | "def" | "func" | "fn") {
            self.declaration_header = true;
            self.declaration_angle_depth = 0;
            return;
        }
        if !self.declaration_header {
            return;
        }
        match text {
            "<" => self.declaration_angle_depth += 1,
            ">" => self.declaration_angle_depth = self.declaration_angle_depth.saturating_sub(1),
            "(" if self.declaration_angle_depth == 0 => self.declaration_header = false,
            "=" | ";" | "{" | "}" => self.declaration_header = false,
            _ => {}
        }
    }

    fn global(&mut self, token: &SourceToken) {
        let text = token.text.as_str();
        let is_structure = self.profile.is_structure(text);
        if is_structure && self.declaration_header {
            return;
        }
        if !is_structure && !matches!(text, "{" | "}" | ";" | "else" | "." | "?.") {
            return;
        }
        match text {
            "{" => {
                self.open_if = false;
                self.piles.push(0);
            }
            ";" | "}" => {
                self.open_if = false;
                if text == "}" {
                    self.pop_scope();
                }
                self.state = NsState::BlockEnding;
            }
            "." | "?." => self.state = NsState::MemberName,
            _ if is_structure => {
                if token.member_name {
                    return;
                }
                if text == "else" {
                    self.state = NsState::AfterElse;
                } else {
                    self.if_head = text == "if";
                    self.open_if = self.profile.reuse_if_for_else
                        && text == "if"
                        && self.piles.last() == Some(&0);
                    self.brackets = 0;
                    self.state = if self.open_if {
                        NsState::IfExpressionHead
                    } else {
                        NsState::StructureHead
                    };
                }
            }
            _ => {}
        }
    }

    fn structure_head(&mut self, token: &SourceToken) {
        match token.text.as_str() {
            "(" => self.brackets += 1,
            ")" => self.brackets = self.brackets.saturating_sub(1),
            _ => {}
        }
        if self.brackets > 0 {
            return;
        }
        self.pile_up();
        if self.if_head
            && let Some(open_ifs) = self.open_ifs.as_mut()
        {
            open_ifs.push((self.piles.len(), self.piles.last().copied().unwrap_or(0)));
        }
        self.state = NsState::Global;
        self.process(token);
    }

    fn if_expression_head(&mut self, token: &SourceToken) {
        let text = token.text.as_str();
        if matches!(text, "{" | "}" | ";") || (self.brackets > 0 && self.profile.is_structure(text))
        {
            self.open_if = false;
            self.state = NsState::StructureHead;
        }
        self.structure_head(token);
    }

    fn after_else(&mut self, token: &SourceToken) {
        let text = token.text.as_str();
        if self.open_if {
            self.open_if = false;
            if !matches!(text, "if" | "(" | "->") && !matches!(text, "{" | "}" | ";") {
                self.state = NsState::Global;
                self.process(token);
                return;
            }
        }
        self.if_head = text == "if";
        self.brackets = 0;
        self.state = NsState::StructureHead;
        if text != "if" {
            self.structure_head(token);
        }
    }

    fn block_ending(&mut self, token: &SourceToken) {
        let text = token.text.as_str();
        let decrement = self.profile.is_matching(text) && !token.member_name;
        let mut replaced_if = false;
        if decrement
            && text == "else"
            && let Some(open_ifs) = self.open_ifs.as_mut()
            && open_ifs
                .last()
                .is_some_and(|(scope, _)| *scope == self.piles.len())
        {
            let (_, count) = open_ifs.pop().expect("open if checked above");
            if let Some(current) = self.piles.last_mut() {
                *current = count - 1;
            }
            replaced_if = true;
        }
        if replaced_if {
            self.state = NsState::Global;
            self.process(token);
            return;
        }
        if self
            .open_ifs
            .as_ref()
            .is_some_and(|open_ifs| !open_ifs.is_empty())
            && !decrement
            && !matches!(text, ";" | ")" | "]" | "," | "." | "?.")
        {
            self.close_ifs(self.piles.len());
        }
        self.reset_current(decrement);
        self.state = NsState::Global;
        self.process(token);
    }

    fn member_name(&mut self, token: &SourceToken) {
        self.state = NsState::Global;
        if !self.profile.is_structure(&token.text) {
            self.process(token);
        }
    }

    fn pile_up(&mut self) {
        if self.piles.is_empty() {
            self.piles.push(0);
        }
        if let Some(current) = self.piles.last_mut() {
            *current += 1;
        }
        let start = if self.profile.java_scope {
            (self.top_nesting_level + 1).max(0) as usize
        } else {
            0
        };
        let level = self.piles.get(start..).unwrap_or(&[]).iter().sum::<i64>();
        self.maximum = self.maximum.max(level);
    }

    fn pop_scope(&mut self) {
        if self.open_ifs.is_some() {
            self.close_ifs(self.piles.len());
        }
        if self.piles.len() > 1 {
            self.piles.pop();
        }
    }

    fn close_ifs(&mut self, scope: usize) {
        if let Some(open_ifs) = self.open_ifs.as_mut() {
            while open_ifs
                .last()
                .is_some_and(|(open_scope, _)| *open_scope >= scope)
            {
                open_ifs.pop();
            }
        }
    }

    fn reset_current(&mut self, decrement: bool) {
        if self.piles.is_empty() {
            self.piles.push(0);
        }
        if let Some(current) = self.piles.last_mut() {
            if decrement {
                *current -= 1;
            } else {
                *current = 0;
            }
        }
    }
}

struct PythonNsMachine {
    maximum: i64,
    open_levels: Vec<usize>,
    indents: Vec<usize>,
    brackets: usize,
    last_line: Option<i64>,
    statement_start: bool,
    previous_significant: Option<String>,
}

impl PythonNsMachine {
    fn run(mut self, tokens: &[SourceToken]) -> i64 {
        for token in tokens {
            self.process(token);
        }
        self.maximum
    }

    fn new() -> Self {
        Self {
            maximum: 0,
            open_levels: Vec::new(),
            indents: vec![0],
            brackets: 0,
            last_line: None,
            statement_start: true,
            previous_significant: None,
        }
    }

    fn process(&mut self, token: &SourceToken) {
        self.start_line(token);
        if self.statement_start && token.text == "async" {
            return;
        }
        if self.statement_start && self.is_structure(token) {
            self.open_structure();
        }
        self.update_brackets(token);
        self.statement_start = false;
        if !token.text.trim().is_empty() {
            self.previous_significant = Some(token.text.clone());
        }
    }

    fn start_line(&mut self, token: &SourceToken) {
        let line_changed = Some(token.line) != self.last_line;
        if line_changed && self.brackets == 0 {
            self.statement_start = !self
                .previous_significant
                .as_deref()
                .is_some_and(python_line_continuation);
            if self.statement_start {
                update_indents(&mut self.indents, token.indent);
            }
        } else if line_changed {
            self.statement_start = false;
        }
        self.last_line = Some(token.line);
    }

    fn is_structure(&self, token: &SourceToken) -> bool {
        const STRUCTURES: &[&str] = &[
            "if", "else", "elif", "for", "foreach", "while", "do", "try", "catch", "switch",
            "finally", "except", "with",
        ];
        let text = token.text.as_str();
        !token.member_name
            && !token.optional
            && (STRUCTURES.contains(&text)
                || (text == "match" && token.soft_keyword == SoftKeyword::Match))
    }

    fn open_structure(&mut self) {
        let level = self.indents.len() - 1;
        while self.open_levels.last().is_some_and(|open| *open >= level) {
            self.open_levels.pop();
        }
        self.open_levels.push(level);
        self.maximum = self.maximum.max(self.open_levels.len() as i64);
    }

    fn update_brackets(&mut self, token: &SourceToken) {
        match token.text.as_str() {
            "(" | "[" | "{" => self.brackets += 1,
            ")" | "]" | "}" => self.brackets = self.brackets.saturating_sub(1),
            _ => {}
        }
    }
}

fn indentation_structures(tokens: &[SourceToken]) -> i64 {
    PythonNsMachine::new().run(tokens)
}

fn update_indents(indents: &mut Vec<usize>, spaces: usize) {
    while indents.last().is_some_and(|indent| *indent > spaces) {
        indents.pop();
    }
    if indents.last().is_some_and(|indent| *indent < spaces) {
        indents.push(spaces);
    }
}

fn python_line_continuation(text: &str) -> bool {
    text == "\\" || text == "\\\n" || text.ends_with('\\')
}

fn reset_js_ns(piles: &mut [i64], open_ifs: &mut Vec<(usize, i64)>) {
    while open_ifs
        .last()
        .is_some_and(|(scope, _)| *scope >= piles.len())
    {
        open_ifs.pop();
    }
    if let Some(current) = piles.last_mut() {
        *current = 0;
    }
}

fn legacy_nested_structures(tokens: &[SourceToken], languages: &[String]) -> i64 {
    let mut piles = vec![0_i64];
    let mut maximum = 0_i64;
    let mut block_ending = false;
    let mut structure_head = false;
    let mut head_parens = 0_usize;
    let parenthesized_heads = !languages
        .iter()
        .any(|name| matches!(name.as_str(), "kotlin" | "scala"));
    let groovy = languages.iter().any(|name| name == "groovy");
    let reuse_else_if = languages
        .iter()
        .any(|name| matches!(name.as_str(), "svelte" | "vue"));
    for (index, token) in tokens.iter().enumerate() {
        let text = token.text.as_str();
        if structure_head {
            match text {
                "(" => head_parens += 1,
                ")" => {
                    head_parens = head_parens.saturating_sub(1);
                    if head_parens == 0 {
                        structure_head = false;
                        if let Some(current) = piles.last_mut() {
                            *current += 1;
                        }
                        maximum = maximum.max(piles.iter().sum());
                    }
                }
                _ => {}
            }
            continue;
        }
        if block_ending {
            if reuse_else_if
                && text == "else"
                && tokens.get(index + 1).is_some_and(|next| next.text == "if")
            {
                if let Some(current) = piles.last_mut() {
                    *current -= 1;
                }
            } else if groovy {
                if matches!(text, "else" | "elif" | "catch" | "finally") && !token.member_name {
                    if let Some(current) = piles.last_mut() {
                        *current -= 1;
                    }
                } else if let Some(current) = piles.last_mut() {
                    *current = 0;
                }
            }
            block_ending = false;
        }
        match text {
            "{" => piles.push(0),
            "}" => {
                if piles.len() > 1 {
                    piles.pop();
                }
                block_ending = groovy || reuse_else_if;
            }
            ";" => {
                if let Some(current) = piles.last_mut() {
                    *current = 0;
                }
            }
            _ if matches!(
                text,
                "if" | "for" | "foreach" | "while" | "do" | "try" | "switch" | "with"
            ) && !token.member_name
                && !token.optional =>
            {
                if parenthesized_heads && tokens.get(index + 1).is_some_and(|next| next.text == "(")
                {
                    structure_head = true;
                    head_parens = 0;
                } else {
                    if let Some(current) = piles.last_mut() {
                        *current += 1;
                    }
                    maximum = maximum.max(piles.iter().sum());
                }
            }
            _ => {}
        }
    }
    maximum
}

#[derive(Default)]
struct JsNsMachine {
    piles: Vec<i64>,
    maximum: i64,
    structure_head: bool,
    head_parens: usize,
    open_ifs: Vec<(usize, i64)>,
    if_head: bool,
    do_scopes: Vec<usize>,
    do_tail: bool,
    after_else: bool,
}

impl JsNsMachine {
    fn process(&mut self, tokens: &[SourceToken], index: usize) {
        let token = &tokens[index];
        self.before_token(tokens, index);
        if self.structure_head {
            self.read_structure_head(token);
            return;
        }
        self.else_boundary(tokens, index);
        self.read_token(tokens, index);
    }

    fn statement_end(&self, tokens: &[SourceToken], index: usize) -> bool {
        if super::nd::js_line_end(tokens, index) {
            return true;
        }
        if index == 0 || tokens[index - 1].text != "}" {
            return false;
        }
        let text = tokens[index].text.as_str();
        !matches!(
            text,
            "}" | ")" | "]" | "," | "." | "?." | ";" | "else" | "elif" | "catch" | "finally"
        ) && !(text == "while" && self.do_scopes.last() == Some(&self.piles.len()))
    }

    fn before_token(&mut self, tokens: &[SourceToken], index: usize) {
        let token = &tokens[index];
        let text = token.text.as_str();
        if self.do_tail && super::nd::js_do_tail_end(tokens, index) {
            reset_js_ns(&mut self.piles, &mut self.open_ifs);
            self.do_tail = false;
        }
        if !self.structure_head
            && self.statement_end(tokens, index)
            && !matches!(text, "else" | "elif" | "catch" | "finally")
        {
            reset_js_ns(&mut self.piles, &mut self.open_ifs);
        }
        if text == "while"
            && self.do_scopes.last() == Some(&self.piles.len())
            && index > 0
            && matches!(
                tokens[index - 1].text.as_str(),
                "}" | ";" | "function" | "=>"
            )
        {
            self.do_scopes.pop();
            self.do_tail = true;
            if let Some(current) = self.piles.last_mut() {
                *current = 0;
            }
        }
    }

    fn read_structure_head(&mut self, token: &SourceToken) {
        match token.text.as_str() {
            "(" => self.head_parens += 1,
            ")" => {
                self.head_parens = self.head_parens.saturating_sub(1);
                if self.head_parens == 0 {
                    self.structure_head = false;
                    self.increment_pile();
                }
            }
            _ => {}
        }
    }

    fn increment_pile(&mut self) {
        if let Some(current) = self.piles.last_mut() {
            *current += 1;
        }
        self.maximum = self.maximum.max(self.piles.iter().sum());
        if self.if_head {
            let count = self.piles.last().copied().unwrap_or(0);
            self.open_ifs.push((self.piles.len(), count));
        }
        self.if_head = false;
    }

    fn else_boundary(&mut self, tokens: &[SourceToken], index: usize) {
        let token = &tokens[index];
        if token.text != "else" || token.member_name {
            return;
        }
        let boundary = index > 0 && matches!(tokens[index - 1].text.as_str(), ";" | "}");
        let value_end = super::nd::js_line_end(tokens, index)
            || assignment_boundary(tokens, index)
            || (index > 0 && matches!(tokens[index - 1].text.as_str(), ")" | "]"));
        if !boundary && !value_end {
            return;
        }
        if let Some((scope, count)) = self.open_ifs.last().copied()
            && scope == self.piles.len()
        {
            self.open_ifs.pop();
            if let Some(current) = self.piles.last_mut() {
                *current = count - 1;
            }
        }
    }

    fn read_token(&mut self, tokens: &[SourceToken], index: usize) {
        let token = &tokens[index];
        let text = token.text.as_str();
        if text == "else" && !token.member_name {
            self.after_else = true;
            return;
        }
        let after_else = std::mem::take(&mut self.after_else);
        match text {
            "{" => self.piles.push(0),
            "}" => {
                if self.piles.len() > 1 {
                    self.piles.pop();
                }
            }
            ";" => {
                self.do_tail = false;
                if let Some(current) = self.piles.last_mut() {
                    *current = 0;
                }
            }
            _ if matches!(
                text,
                "if" | "for" | "foreach" | "while" | "do" | "try" | "switch" | "with"
            ) && !token.member_name
                && !token.optional =>
            {
                if after_else && text != "if" && self.open_ifs.is_empty() {
                    self.increment_pile();
                }
                if text == "do" {
                    self.do_scopes.push(self.piles.len());
                }
                self.if_head = text == "if";
                if tokens.get(index + 1).is_some_and(|next| next.text == "(") {
                    self.structure_head = true;
                    self.head_parens = 0;
                } else {
                    self.increment_pile();
                }
            }
            _ => {}
        }
    }
}

fn assignment_boundary(tokens: &[SourceToken], index: usize) -> bool {
    index > 0
        && matches!(tokens[index - 1].text.as_str(), "=" | "=>")
        && tokens[index].line != tokens[index - 1].line
}

fn js_nested_structures(tokens: &[SourceToken]) -> i64 {
    let mut machine = JsNsMachine::default();
    machine.piles.push(0);
    for index in 0..tokens.len() {
        machine.process(tokens, index);
    }
    machine.maximum
}
