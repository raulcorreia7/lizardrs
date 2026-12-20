use super::tables::is_word;
use crate::core::model::FunctionInfo;
use crate::domain::context::{AnalysisContext, Nesting};
use crate::lex::Token;

const MODIFIERS: &[&str] = &[
    "def",
    "void",
    "boolean",
    "byte",
    "char",
    "short",
    "int",
    "long",
    "float",
    "double",
    "public",
    "private",
    "protected",
    "static",
    "final",
    "abstract",
    "synchronized",
    "native",
    "transient",
    "volatile",
    "strictfp",
    "default",
    "sealed",
];
const TYPE_KEYWORDS: &[&str] = &["class", "interface", "enum", "trait", "record"];
const CONTEXTUAL_TYPE_KEYWORDS: &[&str] = &["trait", "record"];
const TYPE_HEADER: &[&str] = &[".", ",", "<", ">", "?", "&", "[", "]", "(", ")", "@"];
const CLOSURE_PARAMETERS: &[&str] = &[",", ".", "<", ">", "..."];
const MEMBER_ACCESS: &[&str] = &[".", "?.", "*.", ".&", ".@", "?.@", "::"];
const KEYWORDS: &[&str] = &[
    "if",
    "else",
    "for",
    "while",
    "do",
    "switch",
    "case",
    "default",
    "try",
    "catch",
    "finally",
    "class",
    "interface",
    "enum",
    "trait",
    "record",
    "new",
    "def",
    "in",
    "return",
    "break",
    "continue",
    "throw",
    "assert",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Global,
    Parameters,
    AfterParameters,
    Throws,
    ClosureParameters,
    NewType,
    NewArrayType,
    TypeName,
    TypeHeader,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ScopeKind {
    Declaration,
    Body,
}

struct Scope {
    id: usize,
    kind: ScopeKind,
    class_name: Option<String>,
    is_enum: bool,
    parens: i64,
}

impl Scope {
    fn new(id: usize, kind: ScopeKind, class_name: Option<String>, is_enum: bool) -> Self {
        Self {
            id,
            kind,
            class_name,
            is_enum,
            parens: 0,
        }
    }
}

pub struct GroovyStates {
    state: State,
    scopes: Vec<Scope>,
    recent: [Option<Token>; 3],
    brackets: Vec<char>,
    closure_parameters: Vec<(Token, Option<bool>)>,
    closure_brackets: Vec<char>,
    closure_default: bool,
    type_arguments: bool,
    type_name: Option<String>,
    type_is_enum: bool,
    new_parens: Vec<(usize, i64)>,
    after_new_arguments: bool,
    last_token: Option<Token>,
    line_boundary: bool,
    next_scope_id: usize,
}

impl GroovyStates {
    pub fn new() -> Self {
        Self {
            state: State::Global,
            scopes: vec![Scope::new(0, ScopeKind::Declaration, None, false)],
            recent: [None, None, None],
            brackets: Vec::new(),
            closure_parameters: Vec::new(),
            closure_brackets: Vec::new(),
            closure_default: false,
            type_arguments: false,
            type_name: None,
            type_is_enum: false,
            new_parens: Vec::new(),
            after_new_arguments: false,
            last_token: None,
            line_boundary: false,
            next_scope_id: 1,
        }
    }

    pub fn read_token(&mut self, token: Token, context: &mut AnalysisContext, line_boundary: bool) {
        self.line_boundary = line_boundary;
        match self.state {
            State::Global => self.global(&token, context),
            State::Parameters => self.parameters(&token, context),
            State::AfterParameters => self.after_parameters(&token, context),
            State::Throws => self.throws(&token, context),
            State::ClosureParameters => self.closure_parameters(&token, context),
            State::NewType => self.new_type(&token, context),
            State::NewArrayType => self.new_array_type(&token, context),
            State::TypeName => self.type_name(&token, context),
            State::TypeHeader => self.type_header(&token, context),
        }
        self.last_token = Some(token);
    }

    fn remember(&mut self, token: Token) {
        let first = self.recent[0].take();
        let second = self.recent[1].take();
        self.recent = [Some(token), first, second];
    }

    fn remember_text(&mut self, text: &str) {
        self.remember(Token::new(text));
    }

    fn recent_text(&self, index: usize) -> Option<String> {
        self.recent[index].as_ref().map(|token| token.text.clone())
    }

    fn last_text(&self) -> Option<String> {
        self.last_token.as_ref().map(|token| token.text.clone())
    }

    fn push_scope(&mut self, kind: ScopeKind, class_name: Option<String>, is_enum: bool) {
        let id = self.next_scope_id;
        self.next_scope_id += 1;
        self.scopes.push(Scope::new(id, kind, class_name, is_enum));
    }

    fn global(&mut self, token: &Token, context: &mut AnalysisContext) {
        if self.line_boundary && self.recent_text(0).as_deref() != Some("=") {
            self.remember_text("\n");
        }
        let scope_index = self.scopes.len() - 1;
        let after_new_arguments = self.after_new_arguments;
        self.after_new_arguments = false;
        let text = token.text.as_str();
        if matches!(text, "(" | "[") {
            if text == "(" && self.starts_method(scope_index) {
                self.start_parameters(context);
                return;
            }
            self.scopes[scope_index].parens += 1;
        } else if matches!(text, ")" | "]") {
            self.scopes[scope_index].parens = (self.scopes[scope_index].parens - 1).max(0);
            let current = (self.scopes[scope_index].id, self.scopes[scope_index].parens);
            if self.new_parens.last() == Some(&current) {
                self.new_parens.pop();
                self.after_new_arguments = true;
            }
        } else if text == "{" {
            self.open_scope(scope_index, after_new_arguments, context);
        } else if text == "}" {
            self.close_scope(context);
        } else if token.member_name {
        } else if text == "new" {
            self.state = State::NewType;
        } else if TYPE_KEYWORDS.contains(&text) {
            self.type_is_enum = text == "enum";
            self.state = State::TypeName;
        }
        self.remember(token.clone());
    }

    fn starts_method(&self, scope_index: usize) -> bool {
        let scope = &self.scopes[scope_index];
        if scope.kind != ScopeKind::Declaration || scope.parens != 0 {
            return false;
        }
        let name = self.recent[0].as_ref();
        let prefix = self.recent[1].as_ref();
        is_name(name)
            && (is_declaration_prefix(prefix)
                || (scope.class_name.as_deref().is_some()
                    && name.is_some_and(|name| {
                        Some(name.text.as_str()) == scope.class_name.as_deref()
                    }))
                || (prefix.is_some_and(|prefix| prefix.text == "\n")
                    && scope.class_name.is_some()
                    && !scope.is_enum))
    }

    fn start_parameters(&mut self, context: &mut AnalysisContext) {
        let name = self.recent_text(0).unwrap_or_default();
        let class_name = self
            .scopes
            .iter()
            .rev()
            .find_map(|scope| scope.class_name.clone());
        context
            .stacked_functions
            .push(context.current_function.clone());
        let top = context.nesting_stack.len() as i64;
        replace_function(context, &name, top);
        let qualified = qualify(class_name.as_deref(), &name);
        context.current_function.name = qualified.clone();
        context.current_function.long_name = qualified;
        context.current_function.defined_in_function = context.stacked_functions.len() > 1;
        self.brackets = vec!['('];
        self.state = State::Parameters;
    }

    fn parameters(&mut self, token: &Token, context: &mut AnalysisContext) {
        settle_type_arguments(&mut self.type_arguments, &mut self.brackets, token);
        let text = token.text.as_str();
        let last_is_type = self
            .last_token
            .as_ref()
            .is_some_and(|last| is_type_name(Some(last)));
        if text == "<" && !last_is_type {
        } else if matches!(text, "(" | "[" | "?[" | "{" | "<") {
            self.brackets
                .push(text.chars().next_back().expect("nonempty token"));
            self.type_arguments = text == "<";
            if text == "{" {
                context.add_bare_nesting();
            }
        } else if matches!(text, ")" | "]" | "}" | ">") {
            if text == "}" {
                context.pop_nesting();
            }
            let opener = match text {
                ")" => '(',
                "]" => '[',
                "}" => '{',
                ">" => '<',
                _ => unreachable!(),
            };
            if text == ">" && self.brackets.last() != Some(&'<') {
            } else {
                while self.brackets.pop() != Some(opener) {
                    if self.brackets.is_empty() {
                        break;
                    }
                }
                if self.brackets.is_empty() {
                    self.state = State::AfterParameters;
                }
                return;
            }
        } else if text == "?" && self.brackets.last() == Some(&'<') {
            context.add_condition(-1);
        }
        if self.brackets.len() == 1 {
            context.parameter(&token.text, None);
        }
    }

    fn after_parameters(&mut self, token: &Token, context: &mut AnalysisContext) {
        if token.text == "{" {
            let decisions = context.current_function.cyclomatic_complexity;
            confirm_function(context);
            context.current_function.cyclomatic_complexity = decisions;
            self.push_scope(ScopeKind::Body, None, false);
            self.state = State::Global;
            self.remember_text("{");
        } else if token.text == "throws" {
            self.state = State::Throws;
        } else {
            fold_into_enclosing_function(context);
            self.state = State::Global;
            self.remember_text(")");
            self.global(token, context);
        }
    }

    fn throws(&mut self, token: &Token, context: &mut AnalysisContext) {
        let text = token.text.as_str();
        let last = self.last_text();
        if text == "{"
            || !(is_word(text) || matches!(text, "," | "." | "<" | ">"))
            || (self.line_boundary && !matches!(last.as_deref(), Some("," | "." | "throws")))
        {
            self.state = State::AfterParameters;
            self.after_parameters(token, context);
        }
    }

    fn open_scope(
        &mut self,
        scope_index: usize,
        after_new_arguments: bool,
        context: &mut AnalysisContext,
    ) {
        if after_new_arguments || self.starts_enum_constant_body(scope_index) {
            self.push_scope(
                ScopeKind::Declaration,
                Some("(anonymous)".to_owned()),
                false,
            );
        } else if self.starts_closure_field(scope_index) {
            let name = self.recent_text(1).unwrap_or_default();
            self.start_closure(&name, context);
            return;
        } else {
            self.push_scope(ScopeKind::Body, None, false);
        }
        context.add_bare_nesting();
        self.remember_text("{");
    }

    fn starts_enum_constant_body(&self, scope_index: usize) -> bool {
        let scope = &self.scopes[scope_index];
        let previous = self.recent[0].as_ref();
        scope.is_enum
            && scope.parens == 0
            && (previous.is_some_and(|token| token.text == ")")
                || (is_name(previous)
                    && previous.is_some_and(|token| !MODIFIERS.contains(&token.text.as_str()))))
    }

    fn starts_closure_field(&self, scope_index: usize) -> bool {
        let scope = &self.scopes[scope_index];
        let before = self.recent[2].as_ref();
        let name = self.recent[1].as_ref();
        let assign = self.recent[0].as_ref();
        if scope.kind != ScopeKind::Declaration
            || scope.parens != 0
            || !assign.is_some_and(|token| token.text == "=")
        {
            return false;
        }
        is_name(name)
            && name.is_some_and(|token| !token.text.starts_with(['\'', '"']))
            && !before.is_some_and(|token| MEMBER_ACCESS.contains(&token.text.as_str()))
    }

    fn start_closure(&mut self, name: &str, context: &mut AnalysisContext) {
        let class_name = self
            .scopes
            .iter()
            .rev()
            .find_map(|scope| scope.class_name.clone());
        push_function(context, &qualify(class_name.as_deref(), name));
        self.push_scope(ScopeKind::Body, None, false);
        self.closure_parameters.clear();
        self.closure_brackets.clear();
        self.closure_default = false;
        self.state = State::ClosureParameters;
        self.remember_text("{");
    }

    fn close_scope(&mut self, context: &mut AnalysisContext) {
        if self.scopes.len() > 1 {
            self.scopes.pop();
        }
        context.pop_nesting();
    }

    fn closure_parameters(&mut self, token: &Token, context: &mut AnalysisContext) {
        settle_type_arguments(&mut self.type_arguments, &mut self.closure_brackets, token);
        let text = token.text.as_str();
        if text == "->" && self.closure_brackets.is_empty() {
            for (parameter, visible) in self.closure_parameters.clone() {
                if visible == Some(true) {
                    context.parameter(&parameter.text, None);
                } else if parameter.text == "?" && visible.is_none() {
                    context.add_condition(-1);
                }
            }
            self.state = State::Global;
            self.remember(token.clone());
            return;
        }
        let hidden = !self.closure_brackets.is_empty();
        if matches!(text, "(" | "[" | "?[")
            || (text == "{" && self.closure_default)
            || (text == "<"
                && self
                    .last_token
                    .as_ref()
                    .is_some_and(|last| is_type_name(Some(last))))
        {
            self.closure_brackets
                .push(text.chars().next_back().expect("nonempty token"));
            self.type_arguments = text == "<";
        } else if matches!(text, ")" | "]" | "}")
            || (text == ">" && self.closure_brackets.last() == Some(&'<'))
        {
            let opener = match text {
                ")" => '(',
                "]" => '[',
                "}" => '{',
                ">" => '<',
                _ => unreachable!(),
            };
            if self.closure_brackets.last() != Some(&opener) {
                self.replay_closure_parameters(token, context);
                return;
            }
            self.closure_brackets.pop();
        } else if text == "," && self.closure_brackets.is_empty() {
            self.closure_default = false;
        } else if text == "=" && self.closure_brackets.is_empty() {
            self.closure_default = true;
        } else if (text == ";" && self.closure_brackets.is_empty())
            || !(self.closure_default
                || CLOSURE_PARAMETERS.contains(&text)
                || is_type_arguments(token)
                || (is_word(text) && !KEYWORDS.contains(&text)))
        {
            self.replay_closure_parameters(token, context);
            return;
        }
        let wildcard = text == "?" && self.closure_brackets.last() == Some(&'<');
        let visible = if wildcard {
            None
        } else {
            Some(!(hidden || !self.closure_brackets.is_empty()))
        };
        self.closure_parameters.push((token.clone(), visible));
    }

    fn replay_closure_parameters(&mut self, token: &Token, context: &mut AnalysisContext) {
        self.state = State::Global;
        for (pending, _) in self.closure_parameters.clone() {
            self.global(&pending, context);
        }
        self.global(token, context);
    }

    fn new_type(&mut self, token: &Token, context: &mut AnalysisContext) {
        let text = token.text.as_str();
        if text == "(" {
            let scope = self.scopes.last().expect("root Groovy scope");
            self.new_parens.push((scope.id, scope.parens));
        } else if text == "[" {
            self.state = State::NewArrayType;
            return;
        } else if is_word(text)
            || matches!(text, "." | "<" | ">" | "," | "?")
            || text.starts_with('<')
        {
            return;
        }
        self.state = State::Global;
        self.global(token, context);
    }

    fn new_array_type(&mut self, token: &Token, context: &mut AnalysisContext) {
        if token.text == "]" {
            self.state = State::NewType;
        } else {
            self.state = State::Global;
            let open = Token::new("[");
            self.global(&open, context);
            self.global(token, context);
        }
    }

    fn type_name(&mut self, token: &Token, context: &mut AnalysisContext) {
        let text = token.text.as_str();
        let previous = self.recent_text(0).unwrap_or_default();
        if is_word(text)
            && (text.chars().next().is_some_and(char::is_uppercase)
                || !CONTEXTUAL_TYPE_KEYWORDS.contains(&previous.as_str()))
        {
            self.type_name = Some(text.to_owned());
            self.state = State::TypeHeader;
            self.remember(token.clone());
        } else {
            self.state = State::Global;
            self.global(token, context);
        }
    }

    fn type_header(&mut self, token: &Token, context: &mut AnalysisContext) {
        let text = token.text.as_str();
        if text == "{" {
            self.push_scope(
                ScopeKind::Declaration,
                self.type_name.clone(),
                self.type_is_enum,
            );
            context.add_bare_nesting();
            self.state = State::Global;
            self.remember_text("{");
        } else if !(is_word(text) || TYPE_HEADER.contains(&text) || text.starts_with('<')) {
            self.state = State::Global;
            self.global(token, context);
        }
    }
}

fn settle_type_arguments(type_arguments: &mut bool, brackets: &mut Vec<char>, token: &Token) {
    if *type_arguments {
        *type_arguments = false;
        if !starts_type(Some(token)) {
            brackets.pop();
        }
    }
}

fn replace_function(context: &mut AnalysisContext, name: &str, top: i64) {
    if context.current_function.name == "*global*" {
        context.global_pseudo_function = context.current_function.clone();
    }
    let mut function = FunctionInfo::new(
        name,
        context.fileinfo.filename.clone(),
        context.current_line,
    );
    function.top_nesting_level = top;
    context.current_function = function;
}

fn push_function(context: &mut AnalysisContext, name: &str) {
    let enclosing = context.current_function.clone();
    let defined = enclosing.name != "*global*";
    if enclosing.name == "*global*" {
        context.global_pseudo_function = enclosing.clone();
    }
    context.stacked_functions.push(enclosing);
    let top = context.nesting_stack.len() as i64;
    let mut function = FunctionInfo::new(
        name,
        context.fileinfo.filename.clone(),
        context.current_line,
    );
    function.top_nesting_level = top;
    function.defined_in_function = defined;
    context.current_function = function;
    context
        .nesting_stack
        .push(Nesting::Function(name.to_owned()));
}

fn confirm_function(context: &mut AnalysisContext) {
    context.current_function.cyclomatic_complexity = 1;
    context
        .nesting_stack
        .push(Nesting::Function(context.current_function.name.clone()));
}

fn fold_into_enclosing_function(context: &mut AnalysisContext) {
    let dropped = context.current_function.clone();
    let mut enclosing = context
        .stacked_functions
        .pop()
        .unwrap_or_else(|| context.global_pseudo_function.clone());
    enclosing.nloc += dropped.nloc;
    enclosing.token_count += dropped.token_count;
    context.current_function = enclosing;
}

fn qualify(class_name: Option<&str>, name: &str) -> String {
    class_name
        .map(|class_name| format!("{class_name}::{name}"))
        .unwrap_or_else(|| name.to_owned())
}

fn is_name(token: Option<&Token>) -> bool {
    let Some(token) = token else {
        return false;
    };
    let text = token.text.as_str();
    (is_word(text) && !is_statement_word(text) && !token.member_name)
        || text.starts_with(['\'', '"'])
}

fn is_statement_word(text: &str) -> bool {
    KEYWORDS.contains(&text)
        && !MODIFIERS.contains(&text)
        && !CONTEXTUAL_TYPE_KEYWORDS.contains(&text)
}

fn is_declaration_prefix(token: Option<&Token>) -> bool {
    let Some(token) = token else {
        return false;
    };
    MODIFIERS.contains(&token.text.as_str())
        || token.text.chars().next().is_some_and(char::is_uppercase)
        || token
            .text
            .chars()
            .next_back()
            .is_some_and(|character| matches!(character, '>' | ']'))
}

fn is_type_name(token: Option<&Token>) -> bool {
    token.is_some_and(|token| {
        is_word(token.text.as_str()) && token.text.chars().next().is_some_and(char::is_uppercase)
    })
}

fn starts_type(token: Option<&Token>) -> bool {
    token.is_some_and(|token| {
        is_type_name(Some(token)) || token.text == "?" || is_type_arguments(token)
    })
}

fn is_type_arguments(token: &Token) -> bool {
    token.text.len() > 1
        && token.text.starts_with('<')
        && token.text.ends_with('>')
        && token.text != "<=>"
}
