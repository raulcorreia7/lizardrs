use crate::domain::context::AnalysisContext;
use crate::domain::lang::ReaderSpec;
use crate::lex::{tokenize_with_options, Token, TokenizeOptions};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["sql", "pks", "pkb", "pls", "plb", "pck"],
    language_names: &["plsql", "pl/sql"],
    conditions: &["if", "elsif", "when", "while", "for", "and", "or"],
    tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: true,
    analyze,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum PlsqlState {
    Global,
    ProcedureName,
    ProcedureAfterName,
    ProcedureNameAfterDot,
    FunctionName,
    FunctionAfterName,
    FunctionNameAfterDot,
    ReturnType,
    Parameters,
    AfterParameters,
    TriggerName,
    TriggerAfterName,
    TriggerNameAfterDot,
    BeforeBegin,
    Body,
}

struct PlsqlReader {
    state: PlsqlState,
    declaring_nested_function: bool,
    nested_br_level: Option<i64>,
    br_count: i64,
    loop_has_control: bool,
    param_paren_depth: usize,
    param_tokens: Vec<String>,
    seen_trigger_name_token: bool,
}

impl PlsqlReader {
    fn new() -> Self {
        Self {
            state: PlsqlState::Global,
            declaring_nested_function: false,
            nested_br_level: None,
            br_count: 0,
            loop_has_control: false,
            param_paren_depth: 0,
            param_tokens: Vec::new(),
            seen_trigger_name_token: false,
        }
    }

    fn process(&mut self, token: Token, context: &mut AnalysisContext) {
        match self.state {
            PlsqlState::Global => self.global(token),
            PlsqlState::ProcedureName => self.procedure_name(token, context),
            PlsqlState::ProcedureAfterName => self.procedure_after_name(token, context),
            PlsqlState::ProcedureNameAfterDot => {
                self.procedure_name_after_dot(token, context)
            }
            PlsqlState::FunctionName => self.function_name(token, context),
            PlsqlState::FunctionAfterName => self.function_after_name(token, context),
            PlsqlState::FunctionNameAfterDot => self.function_name_after_dot(token, context),
            PlsqlState::ReturnType => self.return_type(token, context),
            PlsqlState::Parameters => self.parameters(token, context),
            PlsqlState::AfterParameters => self.after_parameters(token, context),
            PlsqlState::TriggerName => self.trigger_name(token, context),
            PlsqlState::TriggerAfterName => self.trigger_after_name(token, context),
            PlsqlState::TriggerNameAfterDot => self.trigger_name_after_dot(token, context),
            PlsqlState::BeforeBegin => self.before_begin(token, context),
            PlsqlState::Body => self.body(token, context),
        }
    }

    fn global(&mut self, token: Token) {
        if keyword(&token, "procedure") {
            self.state = PlsqlState::ProcedureName;
        } else if keyword(&token, "function") {
            self.state = PlsqlState::FunctionName;
        } else if keyword(&token, "trigger") {
            self.state = PlsqlState::TriggerName;
        }
    }

    fn procedure_name(&mut self, token: Token, context: &mut AnalysisContext) {
        if plsql_space(&token) {
            return;
        }
        if token.text == "(" {
            self.start_parameters(context);
        } else if keyword(&token, "is") || keyword(&token, "as") {
            context.confirm_new_function();
            self.state = PlsqlState::BeforeBegin;
        } else {
            self.start_named_function(&token.text, context);
            self.state = PlsqlState::ProcedureAfterName;
        }
    }

    fn procedure_after_name(&mut self, token: Token, context: &mut AnalysisContext) {
        if token.text == "." {
            self.state = PlsqlState::ProcedureNameAfterDot;
        } else if token.text == "(" {
            self.start_parameters(context);
        } else if keyword(&token, "is") || keyword(&token, "as") {
            context.confirm_new_function();
            self.state = PlsqlState::BeforeBegin;
        }
    }

    fn procedure_name_after_dot(&mut self, token: Token, context: &mut AnalysisContext) {
        if plsql_space(&token) {
            return;
        }
        context.current_function.name = token.text;
        self.state = PlsqlState::ProcedureAfterName;
    }

    fn function_name(&mut self, token: Token, context: &mut AnalysisContext) {
        if plsql_space(&token) {
            return;
        }
        if token.text == "(" {
            self.start_parameters(context);
        } else if keyword(&token, "return") {
            self.state = PlsqlState::ReturnType;
        } else if keyword(&token, "is") || keyword(&token, "as") {
            context.confirm_new_function();
            self.state = PlsqlState::BeforeBegin;
        } else {
            self.start_named_function(&token.text, context);
            self.state = PlsqlState::FunctionAfterName;
        }
    }

    fn function_after_name(&mut self, token: Token, context: &mut AnalysisContext) {
        if token.text == "." {
            self.state = PlsqlState::FunctionNameAfterDot;
        } else if token.text == "(" {
            self.start_parameters(context);
        } else if keyword(&token, "return") {
            self.state = PlsqlState::ReturnType;
        } else if keyword(&token, "is") || keyword(&token, "as") {
            context.confirm_new_function();
            self.state = PlsqlState::BeforeBegin;
        }
    }

    fn function_name_after_dot(&mut self, token: Token, context: &mut AnalysisContext) {
        if plsql_space(&token) {
            return;
        }
        context.current_function.name = token.text;
        self.state = PlsqlState::FunctionAfterName;
    }

    fn return_type(&mut self, token: Token, context: &mut AnalysisContext) {
        if keyword(&token, "is") || keyword(&token, "as") {
            context.confirm_new_function();
            self.state = PlsqlState::BeforeBegin;
        }
    }

    fn start_parameters(&mut self, context: &mut AnalysisContext) {
        self.param_paren_depth = 0;
        self.param_tokens.clear();
        context.add_to_long_name("(");
        self.state = PlsqlState::Parameters;
    }

    fn parameters(&mut self, token: Token, context: &mut AnalysisContext) {
        if plsql_space(&token) {
            return;
        }
        match token.text.as_str() {
            "(" => {
                self.param_paren_depth += 1;
                self.param_tokens.push(token.text);
            }
            ")" => {
                if self.param_paren_depth > 0 {
                    self.param_paren_depth -= 1;
                    self.param_tokens.push(token.text);
                } else {
                    push_parameter(&mut self.param_tokens, context);
                    context.add_to_long_name(")");
                    self.state = PlsqlState::AfterParameters;
                }
            }
            "," if self.param_paren_depth == 0 => {
                push_parameter(&mut self.param_tokens, context);
            }
            _ => self.param_tokens.push(token.text),
        }
    }

    fn after_parameters(&mut self, token: Token, context: &mut AnalysisContext) {
        if keyword(&token, "return") {
            self.state = PlsqlState::ReturnType;
        } else if keyword(&token, "is") || keyword(&token, "as") {
            context.confirm_new_function();
            self.state = PlsqlState::BeforeBegin;
        }
    }

    fn trigger_name(&mut self, token: Token, context: &mut AnalysisContext) {
        if plsql_space(&token) {
            return;
        }
        context.try_new_function(&token.text);
        self.seen_trigger_name_token = false;
        self.state = PlsqlState::TriggerAfterName;
    }

    fn trigger_after_name(&mut self, token: Token, context: &mut AnalysisContext) {
        if token.text == "." && !self.seen_trigger_name_token {
            self.state = PlsqlState::TriggerNameAfterDot;
            return;
        }
        if !plsql_space(&token) {
            self.seen_trigger_name_token = true;
        }
        if keyword(&token, "declare") {
            context.confirm_new_function();
            self.state = PlsqlState::BeforeBegin;
        } else if keyword(&token, "begin") {
            context.confirm_new_function();
            self.br_count = 1;
            self.state = PlsqlState::Body;
        }
    }

    fn trigger_name_after_dot(&mut self, token: Token, context: &mut AnalysisContext) {
        if plsql_space(&token) {
            return;
        }
        context.current_function.name = token.text;
        self.seen_trigger_name_token = false;
        self.state = PlsqlState::TriggerAfterName;
    }

    fn before_begin(&mut self, token: Token, _context: &mut AnalysisContext) {
        if keyword(&token, "procedure") {
            self.declaring_nested_function = true;
            self.nested_br_level.get_or_insert(0);
            self.state = PlsqlState::ProcedureName;
        } else if keyword(&token, "function") {
            self.declaring_nested_function = true;
            self.nested_br_level.get_or_insert(0);
            self.state = PlsqlState::FunctionName;
        } else if keyword(&token, "begin") {
            self.br_count = self.nested_br_level.take().map_or(1, |level| level + 1);
            self.state = PlsqlState::Body;
        }
    }

    fn body(&mut self, token: Token, context: &mut AnalysisContext) {
        if token
            .text
            .get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("end_"))
        {
            self.loop_has_control = false;
            return;
        }
        if keyword(&token, "procedure") {
            self.state = PlsqlState::ProcedureName;
            return;
        }
        if keyword(&token, "function") {
            self.state = PlsqlState::FunctionName;
            return;
        }
        if keyword(&token, "for") || keyword(&token, "while") {
            self.loop_has_control = true;
        } else if keyword(&token, "loop") {
            if !self.loop_has_control {
                context.add_condition(1);
            }
            self.loop_has_control = false;
        }
        if keyword(&token, "begin") {
            self.br_count += 1;
            context.add_bare_nesting();
        } else if keyword(&token, "end") {
            self.br_count -= 1;
            if self.br_count == 0 {
                let has_parent = !context.stacked_functions.is_empty();
                context.end_of_function();
                self.state = if has_parent {
                    PlsqlState::BeforeBegin
                } else {
                    PlsqlState::Global
                };
            } else {
                context.pop_nesting();
            }
        }
    }

    fn start_named_function(&mut self, name: &str, context: &mut AnalysisContext) {
        if self.declaring_nested_function {
            context.push_new_function(name);
            self.declaring_nested_function = false;
        } else {
            context.try_new_function(name);
        }
    }
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut reader = PlsqlReader::new();
    for token in tokens {
        if let Some(token) = context.process_token(token) {
            reader.process(token, context);
        }
    }
    context.pending_function = false;
    if reader.state != PlsqlState::Global {
        while context.current_function.name != "*global*" {
            if let Some(enclosing) = context.stacked_functions.pop() {
                context.current_function = enclosing;
            } else {
                context.current_function = context.global_pseudo_function.clone();
            }
        }
    }
    Ok(())
}

fn keyword(token: &Token, expected: &str) -> bool {
    token.text.eq_ignore_ascii_case(expected)
}

fn plsql_space(token: &Token) -> bool {
    token.is_whitespace() || token.is_newline() || token.text.trim().is_empty()
}

fn push_parameter(current: &mut Vec<String>, context: &mut AnalysisContext) {
    if current.is_empty() {
        return;
    }
    let declaration = current.join(" ");
    let name = current[0].clone();
    if context.current_function.full_parameters.is_empty() {
        context.add_to_long_name(&declaration);
    } else {
        context.add_to_long_name(&format!(", {declaration}"));
    }
    context.current_function.full_parameters.push(declaration);
    context
        .current_function
        .parameter_names
        .get_or_insert_with(Vec::new)
        .push(name);
    current.clear();
}

fn tokenize(source: &str) -> Vec<Token> {
    let tokens = tokenize_with_options(
        source,
        TokenizeOptions {
            plsql: true,
            ..TokenizeOptions::default()
        },
    );
    normalize_plsql_tokens(tokens)
}

fn normalize_plsql_tokens(tokens: Vec<Token>) -> Vec<Token> {
    let mut merged = Vec::with_capacity(tokens.len());
    let mut index = 0;
    while index < tokens.len() {
        if tokens[index].text.eq_ignore_ascii_case("end") {
            let mut next = index + 1;
            while next < tokens.len()
                && tokens[next].is_whitespace()
                && !tokens[next].is_newline()
            {
                next += 1;
            }
            if next < tokens.len() && is_plsql_end_keyword(&tokens[next].text) {
                let mut token = Token::new(format!(
                    "END_{}",
                    tokens[next].text.to_uppercase()
                ));
                token.space_before = tokens[index].space_before;
                merged.push(token);
                index = next + 1;
                continue;
            }
        }
        if tokens[index].text.eq_ignore_ascii_case("exit") {
            let mut next = index + 1;
            while next < tokens.len()
                && tokens[next].is_whitespace()
                && !tokens[next].is_newline()
            {
                next += 1;
            }
            if next < tokens.len() && tokens[next].text.eq_ignore_ascii_case("when") {
                merged.push(tokens[index].clone());
                index = next + 1;
                continue;
            }
        }
        let mut token = tokens[index].clone();
        if token.is_whitespace() {
            token = Token::new(token.text);
        }
        merged.push(token);
        index += 1;
    }
    merged
}

fn is_plsql_end_keyword(token: &str) -> bool {
    ["if", "loop", "case", "while", "for"]
        .iter()
        .any(|keyword| token.eq_ignore_ascii_case(keyword))
}
