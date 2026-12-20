use std::borrow::Cow;

use super::clike_rvalue;
use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_c_family, Token, TokenKind};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["c", "cpp", "cc", "cxx", "h", "hh", "hpp"],
    language_names: &["cpp", "c"],
    conditions: &["if", "for", "while", "catch", "&&", "||", "case", "?"],
    tokenize: tokenize_c_family,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

fn bracket_spelling(token: &str) -> Option<char> {
    if token == "<:" {
        return Some('[');
    }
    if token == ":>" {
        return Some(']');
    }
    if (token.starts_with("<\\") || token.starts_with("<??/")) && token.ends_with(':') {
        return Some('[');
    }
    if (token.starts_with(":\\") || token.starts_with(":??/")) && token.ends_with('>') {
        return Some(']');
    }
    None
}

// =========================================================================
// CLikeNestingStackStates (explicit state machine)
// =========================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
enum NestingState {
    Global,
    Dot,
    TemplateDecl { depth: usize },
    ReadNamespace,
    ReadAttribute { depth: usize },
    ReadNamespaceName { saved: Vec<String> },
}

struct CLikeNesting {
    state: NestingState,
}

const NAMESPACE_SEPARATORS: &[&str] = &["<", ":", "final", "[", "extends", "implements"];

impl CLikeNesting {
    fn new() -> Self {
        Self {
            state: NestingState::Global,
        }
    }

    fn feed(&mut self, token: &str, context: &mut AnalysisContext) {
        match &mut self.state {
            NestingState::Global => {
                if token == "template" {
                    self.state = NestingState::TemplateDecl { depth: 0 };
                } else if token == "." {
                    self.state = NestingState::Dot;
                } else if matches!(token, "struct" | "class" | "namespace" | "union") {
                    self.state = NestingState::ReadNamespace;
                } else if token == "{" {
                    context.add_bare_nesting();
                } else if token == "}" {
                    context.pop_nesting();
                }
            }
            NestingState::Dot => {
                self.state = NestingState::Global;
            }
            NestingState::TemplateDecl { depth } => {
                if token == "<" {
                    *depth += 1;
                } else if token == ">" {
                    *depth = depth.saturating_sub(1);
                }
                if *depth == 0 {
                    self.state = NestingState::Global;
                }
            }
            NestingState::ReadNamespace => {
                if token == "[" {
                    self.state = NestingState::ReadAttribute { depth: 1 };
                } else {
                    self.state = NestingState::ReadNamespaceName { saved: Vec::new() };
                    self.feed(token, context);
                }
            }
            NestingState::ReadAttribute { depth } => {
                if token == "[" {
                    *depth += 1;
                } else if token == "]" {
                    *depth -= 1;
                    if *depth == 0 {
                        self.state = NestingState::ReadNamespace;
                    }
                }
            }
            NestingState::ReadNamespaceName { saved } => {
                if matches!(token, ")" | "(" | "{" | ";") {
                    let ns: String = saved
                        .iter()
                        .take_while(|t| !NAMESPACE_SEPARATORS.contains(&t.as_str()))
                        .map(String::as_str)
                        .collect();
                    self.state = NestingState::Global;
                    if token == "{" {
                        context.add_namespace(&ns);
                    }
                } else {
                    saved.push(token.to_owned());
                }
            }
        }
    }
}

// =========================================================================
// CppStates / CLikeStates (explicit state machine)
// =========================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
enum CppState {
    Global,
    Function,
    InitializerStart,
    Initializer { depth: usize },
    TemplateInName { depth: usize },
    TemplateStart { depth: usize },
    ShiftOrDigraph { depth: usize },
    Operator,
    OperatorNext,
    NameWithSpace,
    Dec { paren_depth: usize, bracket_stack: Vec<char> },
    DecToImp,
    Throw { depth: usize },
    Throws,
    Noexcept,
    TrailingReturn,
    OldCParams { saved: Vec<String> },
    InitList,
    OneInit,
    InitValParen { depth: usize },
    InitValBrace { depth: usize },
    Imp { depth: usize },
    Attribute { depth: usize },
    LambdaCheck,
    LambdaCapture,
    LambdaParams,
    LambdaParamList { bracket_stack: Vec<char> },
    LambdaBody,
    LambdaBodySkip { bracket_stack: Vec<char> },
}

struct CppMachine {
    state: CppState,
    fn_id: u64,
    initializer_type_fn_id: Option<u64>,
}

impl CppMachine {
    fn new() -> Self {
        Self {
            state: CppState::Global,
            fn_id: 0,
            initializer_type_fn_id: None,
        }
    }

    fn try_new_function(&mut self, name: &str, context: &mut AnalysisContext) {
        self.fn_id += 1;
        context.try_new_function(name);
        self.state = if name == "operator" {
            CppState::Operator
        } else {
            CppState::Function
        };
    }

    fn step<'a>(&mut self, token: &'a str, context: &mut AnalysisContext) {
        let mut current = Cow::Borrowed(token);
        let mut queue: Vec<String> = Vec::new();
        loop {
            let mut reprocess = false;
            let state = std::mem::replace(&mut self.state, CppState::Global);
            let tok = current.as_ref();

            match state {
                CppState::Global => {
                    if tok
                        .as_bytes()
                        .first()
                        .is_some_and(|b| b.is_ascii_alphabetic() || matches!(*b, b'_' | b'~'))
                        || tok
                            .chars()
                            .next()
                            .is_some_and(|c| c.is_alphabetic() || matches!(c, '_' | '~'))
                    {
                        self.try_new_function(tok, context);
                    } else if tok == "[" {
                        self.state = CppState::LambdaCheck;
                    } else {
                        self.state = CppState::Global;
                    }
                }
                CppState::Function => {
                    if tok == "=" {
                        self.state = CppState::InitializerStart;
                    } else if tok == "(" {
                        self.state = CppState::Dec {
                            paren_depth: 0,
                            bracket_stack: Vec::new(),
                        };
                        reprocess = true;
                    } else if tok == "::" {
                        context.add_to_function_name(tok);
                        self.state = CppState::NameWithSpace;
                    } else if tok == "<" {
                        self.state = CppState::TemplateInName { depth: 0 };
                        reprocess = true;
                    } else {
                        self.state = CppState::Global;
                        reprocess = true;
                    }
                }
                CppState::InitializerStart => {
                    self.state = CppState::Global;
                    if tok
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_alphabetic() || matches!(c, '_' | '~'))
                    {
                        self.try_new_function(tok, context);
                    } else if tok == "[" {
                        self.state = CppState::LambdaCheck;
                    }
                    if matches!(tok, "sizeof" | "decltype") {
                        self.initializer_type_fn_id = Some(self.fn_id);
                    }
                }
                CppState::Initializer { mut depth } => {
                    if matches!(tok, ";" | "}") && depth == 0 {
                        self.state = CppState::Global;
                    } else {
                        if tok == "{" {
                            depth += 1;
                        } else if tok == "}" {
                            depth = depth.saturating_sub(1);
                        }
                        self.state = CppState::Initializer { depth };
                    }
                }
                CppState::TemplateInName { mut depth } => {
                    let mut next_state = CppState::TemplateInName { depth };
                    if tok == "<" {
                        if depth == 0 {
                            next_state = CppState::TemplateStart { depth: 1 };
                        } else {
                            depth += 1;
                            next_state = CppState::TemplateInName { depth };
                        }
                    } else if tok == ">" {
                        depth = depth.saturating_sub(1);
                        next_state = if depth == 0 {
                            CppState::Function
                        } else {
                            CppState::TemplateInName { depth }
                        };
                    }
                    context.add_to_function_name(tok);
                    self.state = next_state;
                }
                CppState::TemplateStart { depth } => {
                    let mut new_depth = depth;
                    if tok == "<" {
                        new_depth += 1;
                        context.add_to_function_name(tok);
                        self.state = CppState::ShiftOrDigraph { depth: new_depth };
                    } else {
                        self.state = CppState::TemplateInName { depth };
                        reprocess = true;
                    }
                }
                CppState::ShiftOrDigraph { depth } => {
                    if tok == "::" {
                        context.add_to_function_name(tok);
                        self.state = CppState::ShiftOrDigraph { depth };
                    } else if matches!(tok, ":" | ":=")
                        || (tok == ">" && context.current_function.name.ends_with("::"))
                    {
                        self.state = CppState::TemplateInName { depth };
                        reprocess = true;
                    } else {
                        self.state = CppState::Initializer { depth: 0 };
                        reprocess = true;
                    }
                }
                CppState::Operator => {
                    context.add_to_function_name(" ");
                    context.add_to_function_name(tok);
                    self.state = if tok != "(" {
                        CppState::OperatorNext
                    } else {
                        CppState::Operator
                    };
                }
                CppState::OperatorNext => {
                    if tok == "(" {
                        self.state = CppState::Function;
                        reprocess = true;
                    } else if matches!(tok, ";" | "{" | "}") {
                        self.state = CppState::Global;
                        reprocess = true;
                    } else {
                        context.add_to_function_name(" ");
                        context.add_to_function_name(tok);
                        self.state = CppState::OperatorNext;
                    }
                }
                CppState::NameWithSpace => {
                    self.state = if tok == "operator" {
                        CppState::Operator
                    } else {
                        CppState::Function
                    };
                    context.add_to_function_name(tok);
                }
                CppState::Dec {
                    mut paren_depth,
                    mut bracket_stack,
                } => {
                    if tok == "(" {
                        paren_depth += 1;
                    } else if tok == ")" {
                        paren_depth = paren_depth.saturating_sub(1);
                    }
                    let digraph = bracket_spelling(tok);
                    let mut aborted = false;
                    if matches!(tok, "(" | "<") || digraph == Some('[') {
                        bracket_stack.push(digraph.unwrap_or_else(|| tok.chars().next().unwrap()));
                        context.add_to_long_name(tok);
                    } else if matches!(tok, ")" | ">") || digraph == Some(']') {
                        if bracket_stack.pop().is_some() {
                            context.add_to_long_name(tok);
                        } else {
                            aborted = true;
                        }
                    } else if bracket_stack.len() == 1 {
                        if tok != "void" {
                            context.parameter(tok, None);
                        }
                    } else {
                        context.add_to_long_name(tok);
                    }
                    if aborted {
                        self.state = CppState::Global;
                    } else if paren_depth == 0 {
                        self.state = CppState::DecToImp;
                    } else {
                        self.state = CppState::Dec {
                            paren_depth,
                            bracket_stack,
                        };
                    }
                }
                CppState::DecToImp => {
                    if tok == "{" && self.initializer_type_fn_id == Some(self.fn_id) {
                        self.initializer_type_fn_id = None;
                        self.state = CppState::Initializer { depth: 1 };
                    } else if matches!(tok, "const" | "&" | "&&") {
                        context.add_to_long_name(&format!(" {tok}"));
                        self.state = CppState::DecToImp;
                    } else if tok == "throw" {
                        self.state = CppState::Throw { depth: 0 };
                    } else if tok == "throws" {
                        self.state = CppState::Throws;
                    } else if tok == "->" {
                        self.state = CppState::TrailingReturn;
                    } else if tok == "noexcept" {
                        self.state = CppState::Noexcept;
                    } else if tok == "(" {
                        let long_name = context.current_function.long_name.clone();
                        self.try_new_function(&long_name, context);
                        reprocess = true;
                    } else if tok == "{" {
                        context.confirm_new_function();
                        self.state = CppState::Imp { depth: 1 };
                    } else if tok == ":" {
                        self.state = CppState::InitList;
                    } else if tok == "[" {
                        self.state = CppState::Attribute { depth: 0 };
                        reprocess = true;
                    } else if !tok
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_alphabetic() || c == '_')
                    {
                        context.abandon_declaration();
                        self.state = CppState::Global;
                        reprocess = true;
                    } else {
                        self.state = CppState::OldCParams {
                            saved: vec![tok.to_owned()],
                        };
                    }
                }
                CppState::Throw { mut depth } => {
                    if tok == "(" {
                        depth += 1;
                    } else if tok == ")" {
                        depth = depth.saturating_sub(1);
                    }
                    self.state = if depth == 0 {
                        CppState::DecToImp
                    } else {
                        CppState::Throw { depth }
                    };
                }
                CppState::Throws | CppState::TrailingReturn => {
                    if matches!(tok, ";" | "{") {
                        self.state = CppState::DecToImp;
                        reprocess = true;
                    } else {
                        self.state = state;
                    }
                }
                CppState::Noexcept => {
                    self.state = if tok == "(" {
                        CppState::Throw { depth: 0 }
                    } else {
                        CppState::DecToImp
                    };
                    reprocess = true;
                }
                CppState::OldCParams { mut saved } => {
                    saved.push(tok.to_owned());
                    if saved.len() == 2 && matches!(tok, ";" | "=" | "{") {
                        self.state = CppState::DecToImp;
                        reprocess = true;
                    } else if tok == ";" {
                        self.state = CppState::DecToImp;
                    } else if tok == "(" && saved.len() == 2 && saved[0] == "requires" {
                        self.state = CppState::Throw { depth: 0 };
                        reprocess = true;
                    } else if matches!(tok, "{" | "(") {
                        self.state = CppState::Global;
                        for prev in saved.into_iter().rev() {
                            queue.push(prev);
                        }
                    } else {
                        self.state = CppState::OldCParams { saved };
                    }
                }
                CppState::InitList => {
                    if tok == "{" {
                        context.confirm_new_function();
                        self.state = CppState::Imp { depth: 1 };
                    } else {
                        self.state = CppState::OneInit;
                    }
                }
                CppState::OneInit => {
                    if tok == "(" {
                        self.state = CppState::InitValParen { depth: 1 };
                    } else if tok == "{" {
                        self.state = CppState::InitValBrace { depth: 1 };
                    } else {
                        self.state = CppState::OneInit;
                    }
                }
                CppState::InitValParen { mut depth } => {
                    if tok == "(" {
                        depth += 1;
                    } else if tok == ")" {
                        depth -= 1;
                    }
                    self.state = if depth == 0 {
                        CppState::InitList
                    } else {
                        CppState::InitValParen { depth }
                    };
                }
                CppState::InitValBrace { mut depth } => {
                    if tok == "{" {
                        depth += 1;
                    } else if tok == "}" {
                        depth -= 1;
                    }
                    self.state = if depth == 0 {
                        CppState::InitList
                    } else {
                        CppState::InitValBrace { depth }
                    };
                }
                CppState::Imp { mut depth } => {
                    if tok == "{" {
                        depth += 1;
                    } else if tok == "}" {
                        depth = depth.saturating_sub(1);
                    }
                    self.state = if depth == 0 {
                        CppState::Global
                    } else {
                        CppState::Imp { depth }
                    };
                }
                CppState::Attribute { mut depth } => {
                    if tok == "[" {
                        depth += 1;
                    } else if tok == "]" {
                        depth = depth.saturating_sub(1);
                    }
                    self.state = if depth == 0 {
                        CppState::DecToImp
                    } else {
                        CppState::Attribute { depth }
                    };
                }
                CppState::LambdaCheck => {
                    if tok == "]" {
                        self.state = CppState::LambdaParams;
                    } else if tok == "[" {
                        self.state = CppState::Attribute { depth: 1 };
                    } else {
                        self.state = CppState::LambdaCapture;
                    }
                }
                CppState::LambdaCapture => {
                    self.state = if tok == "]" {
                        CppState::LambdaParams
                    } else {
                        CppState::LambdaCapture
                    };
                }
                CppState::LambdaParams => {
                    if tok == "(" {
                        self.state = CppState::LambdaParamList {
                            bracket_stack: vec!['('],
                        };
                    } else {
                        self.state = CppState::LambdaBody;
                        reprocess = true;
                    }
                }
                CppState::LambdaParamList { mut bracket_stack } => {
                    if tok == "(" {
                        bracket_stack.push('(');
                    } else if tok == ")" {
                        if bracket_stack.last() == Some(&'(') {
                            bracket_stack.pop();
                            if bracket_stack.is_empty() {
                                self.state = CppState::LambdaBody;
                                if let Some(t) = queue.pop() {
                                    current = Cow::Owned(t);
                                    continue;
                                }
                                break;
                            }
                        }
                    } else if matches!(tok, "<" | "[") {
                        bracket_stack.push(tok.chars().next().unwrap());
                    } else if tok == ">" && bracket_stack.last() == Some(&'<') {
                        bracket_stack.pop();
                    } else if tok == "]" && bracket_stack.last() == Some(&'[') {
                        bracket_stack.pop();
                    }
                    self.state = CppState::LambdaParamList { bracket_stack };
                }
                CppState::LambdaBody => {
                    if tok == "{" {
                        self.state = CppState::LambdaBodySkip {
                            bracket_stack: vec!['{'],
                        };
                    } else if matches!(tok, ";" | "," | ")") {
                        self.state = CppState::Global;
                        reprocess = true;
                    } else {
                        self.state = CppState::LambdaBody;
                    }
                }
                CppState::LambdaBodySkip { mut bracket_stack } => {
                    if tok == "{" {
                        bracket_stack.push('{');
                    } else if tok == "}" && bracket_stack.last() == Some(&'{') {
                        bracket_stack.pop();
                        if bracket_stack.is_empty() {
                            self.state = CppState::Global;
                            if let Some(t) = queue.pop() {
                                current = Cow::Owned(t);
                                continue;
                            }
                            break;
                        }
                    }
                    self.state = CppState::LambdaBodySkip { bracket_stack };
                }
            }

            if reprocess {
                continue;
            } else if let Some(tok) = queue.pop() {
                current = Cow::Owned(tok);
            } else {
                break;
            }
        }
    }
}

fn parse_macro(text: &str) -> Option<(&str, &str)> {
    let rest = text.strip_prefix('#')?.trim_start();
    let end = rest
        .find(|c: char| !c.is_alphanumeric() && c != '_')
        .unwrap_or(rest.len());
    if end == 0 {
        return None;
    }
    Some((&rest[..end], rest[end..].trim_start()))
}

pub fn analyze(
    filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    context.discard_unclosed_function = true;
    let recognize_references = !filename.to_ascii_lowercase().ends_with(".c");
    let count_and = context.conditions.contains("&&");
    let mut machine = CppMachine::new();
    let mut nesting = CLikeNesting::new();
    let mut rvalue = (count_and && tokens.iter().any(|t| t.text == "&&"))
        .then(|| clike_rvalue::ReferenceClassifier::new(recognize_references, count_and));
    let mut tilde = false;

    for token in tokens {
        if tilde {
            tilde = false;
            let combined = Token::new(format!("~{}", token.text));
            if let Some(processed) = context.process_token_ref(&combined) {
                if let Some(rv) = rvalue.as_mut() {
                    let adj = rv.process(&processed);
                    if adj != 0 {
                        context.add_condition(adj);
                    }
                }
                let t = processed.text.as_str();
                machine.step(t, context);
                nesting.feed(t, context);
            }
            continue;
        }
        if token.text == "~" && token.kind == TokenKind::Code {
            tilde = true;
            continue;
        }
        if token.kind == TokenKind::Preprocessor {
            if let Some((directive, remainder)) = parse_macro(&token.text) {
                match directive {
                    "if" | "ifdef" | "elif" => context.add_condition(1),
                    "include" => {
                        for synthetic in [
                            Token::new("#include"),
                            Token::new(if remainder.is_empty() {
                                "\"\""
                            } else {
                                remainder
                            }),
                        ] {
                            if let Some(processed) = context.process_token_ref(&synthetic) {
                                if let Some(rv) = rvalue.as_mut() {
                                    let adj = rv.process(&processed);
                                    if adj != 0 {
                                        context.add_condition(adj);
                                    }
                                }
                                let t = processed.text.as_str();
                                machine.step(t, context);
                                nesting.feed(t, context);
                            }
                        }
                    }
                    _ => {}
                }
                for _ in 0..remainder.matches('\n').count() {
                    let nl = Token::with_kind("\n", TokenKind::Newline);
                    let _ = context.process_token_ref(&nl);
                }
            }
            continue;
        }
        if token.is_newline() || token.is_comment() {
            let _ = context.process_token_ref(&token);
            continue;
        }
        if token.is_whitespace() {
            continue;
        }

        let Some(processed) = context.process_token_ref(&token) else {
            continue;
        };
        if let Some(rv) = rvalue.as_mut() {
            let adj = rv.process(&processed);
            if adj != 0 {
                context.add_condition(adj);
            }
        }
        let t = processed.text.as_str();
        machine.step(t, context);
        nesting.feed(t, context);
    }

    Ok(())
}
