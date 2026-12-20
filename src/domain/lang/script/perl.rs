use crate::domain::context::AnalysisContext;
use crate::domain::lang::ReaderSpec;
use crate::lex::{tokenize_perl, Token};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["pl", "pm"],
    language_names: &["perl"],
    conditions: &[
        "if", "elsif", "unless", "while", "until", "for", "foreach", "when", "given", "default",
        "do", "&&", "||", "and", "or", "?", ":",
    ],
    tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum PerlState {
    Global,
    Package,
    Variable,
    Assignment,
    FunctionDecl,
    FunctionPrototype,
    FunctionCall,
    AnonSub,
    AnonBraceSearch,
    FunctionBody,
    NestedSubDecl,
    NestedNamedBraceSearch,
    NestedSubBody,
    NestedCall,
    NestedAnonSearch,
    NestedAnonBody,
}

struct PerlReader {
    state: PerlState,
    package_name: String,
    function_name: String,
    variable_name: String,
    brace_count: i64,
    paren_count: i64,
    in_attribute: bool,
}

impl PerlReader {
    fn new() -> Self {
        Self {
            state: PerlState::Global,
            package_name: String::new(),
            function_name: String::new(),
            variable_name: String::new(),
            brace_count: 0,
            paren_count: 0,
            in_attribute: false,
        }
    }

    fn run(mut self, tokens: Vec<Token>, context: &mut AnalysisContext) -> Result<(), String> {
        for token in tokens {
            let processed = context.process_token(token.clone());
            if token.is_comment() || token.is_newline() || token.is_whitespace() {
                continue;
            }
            let Some(processed) = processed else {
                continue;
            };
            let text = processed.text.as_str();
            match self.state {
                PerlState::Global => self.global(text),
                PerlState::Package => self.package(text),
                PerlState::Variable => self.variable(text),
                PerlState::Assignment => self.assignment(text),
                PerlState::FunctionDecl => self.function_decl(text, context),
                PerlState::FunctionPrototype => self.function_prototype(text),
                PerlState::FunctionCall => self.function_call(text, context),
                PerlState::AnonSub => self.anon_sub(text, context),
                PerlState::AnonBraceSearch => self.anon_brace_search(text),
                PerlState::FunctionBody => self.function_body(text, context),
                PerlState::NestedSubDecl => self.nested_sub_decl(text, context),
                PerlState::NestedNamedBraceSearch => {
                    self.nested_named_brace_search(text, context)
                }
                PerlState::NestedSubBody => self.nested_sub_body(text, context),
                PerlState::NestedCall => self.nested_call(text, context),
                PerlState::NestedAnonSearch => self.nested_anon_search(text),
                PerlState::NestedAnonBody => self.nested_anon_body(text, context),
            }
        }
        Ok(())
    }

    fn start_function(&self, context: &mut AnalysisContext, name: &str) {
        let name = if self.package_name.is_empty() {
            name.to_owned()
        } else {
            format!("{}::{name}", self.package_name)
        };
        context.replace_function_unqualified(&name);
    }

    fn global(&mut self, text: &str) {
        match text {
            "package" => self.state = PerlState::Package,
            "sub" => {
                self.function_name.clear();
                self.state = PerlState::FunctionDecl;
            }
            "{" => self.brace_count += 1,
            "}" => self.brace_count -= 1,
            "(" => {
                self.paren_count += 1;
                self.state = PerlState::FunctionCall;
            }
            "$" | "my" | "our" | "local" => {
                self.variable_name.clear();
                self.state = PerlState::Variable;
            }
            _ => {}
        }
    }

    fn package(&mut self, text: &str) {
        self.package_name = text.to_owned();
        self.state = PerlState::Global;
    }

    fn variable(&mut self, text: &str) {
        match text {
            "$" => {}
            "=" => self.state = PerlState::Assignment,
            ";" => {
                self.variable_name.clear();
                self.state = PerlState::Global;
            }
            _ if self.variable_name.is_empty() => self.variable_name = text.to_owned(),
            _ => {}
        }
    }

    fn assignment(&mut self, text: &str) {
        match text {
            "sub" => self.state = PerlState::AnonSub,
            ";" => {
                self.variable_name.clear();
                self.state = PerlState::Global;
            }
            _ => {}
        }
    }

    fn function_decl(&mut self, text: &str, context: &mut AnalysisContext) {
        match text {
            "{" => {
                self.brace_count = 1;
                if !self.function_name.is_empty() {
                    self.start_function(context, &self.function_name.clone());
                }
                self.state = PerlState::FunctionBody;
            }
            ":" => self.in_attribute = true,
            ";" => {
                if !self.function_name.is_empty() {
                    self.start_function(context, &self.function_name.clone());
                    context.end_of_function();
                }
                self.state = PerlState::Global;
            }
            "(" => {
                self.paren_count = 1;
                self.state = PerlState::FunctionPrototype;
            }
            "sub" => {
                self.start_function(context, "<anonymous>");
                self.state = PerlState::AnonBraceSearch;
            }
            _ => {
                if self.in_attribute {
                    self.in_attribute = false;
                } else {
                    self.function_name = text.to_owned();
                }
            }
        }
    }

    fn function_prototype(&mut self, text: &str) {
        match text {
            "(" => self.paren_count += 1,
            ")" => {
                self.paren_count -= 1;
                if self.paren_count == 0 {
                    self.state = PerlState::FunctionDecl;
                }
            }
            _ => {}
        }
    }

    fn function_call(&mut self, text: &str, context: &mut AnalysisContext) {
        match text {
            "sub" => {
                self.start_function(context, "<anonymous>");
                self.state = PerlState::AnonBraceSearch;
            }
            ")" => {
                self.paren_count -= 1;
                if self.paren_count == 0 {
                    self.state = PerlState::Global;
                }
            }
            "(" => self.paren_count += 1,
            _ => {}
        }
    }

    fn anon_sub(&mut self, text: &str, context: &mut AnalysisContext) {
        if text == "{" {
            self.brace_count = 1;
            let name = if self.variable_name.is_empty() {
                "<anonymous>".to_owned()
            } else {
                format!("${}", self.variable_name)
            };
            self.start_function(context, &name);
            self.state = PerlState::FunctionBody;
        }
    }

    fn anon_brace_search(&mut self, text: &str) {
        match text {
            "{" => {
                self.brace_count = 1;
                self.state = PerlState::FunctionBody;
            }
            "(" => self.paren_count += 1,
            ")" => {
                self.paren_count -= 1;
                if self.paren_count == 0 {
                    self.state = PerlState::Global;
                }
            }
            _ => {}
        }
    }

    fn function_body(&mut self, text: &str, context: &mut AnalysisContext) {
        match text {
            "{" => self.brace_count += 1,
            "}" => {
                self.brace_count -= 1;
                if self.brace_count == 0 {
                    context.end_of_function();
                    self.state = PerlState::Global;
                }
            }
            "?" | ":" => context.add_condition(1),
            "sub" => self.state = PerlState::NestedSubDecl,
            "(" => {
                self.paren_count += 1;
                self.state = PerlState::NestedCall;
            }
            _ => {}
        }
    }

    fn nested_sub_decl(&mut self, text: &str, context: &mut AnalysisContext) {
        if text == "{" {
            self.brace_count += 1;
            context.add_condition(1);
            self.state = PerlState::FunctionBody;
        } else {
            self.start_function(context, text);
            self.state = PerlState::NestedNamedBraceSearch;
        }
    }

    fn nested_named_brace_search(&mut self, text: &str, context: &mut AnalysisContext) {
        match text {
            "{" => {
                self.brace_count = 1;
                self.state = PerlState::NestedSubBody;
            }
            ":" => self.in_attribute = true,
            ";" => {
                context.end_of_function();
                self.state = PerlState::FunctionBody;
            }
            _ => {}
        }
    }

    fn nested_sub_body(&mut self, text: &str, context: &mut AnalysisContext) {
        match text {
            "{" => self.brace_count += 1,
            "}" => {
                self.brace_count -= 1;
                if self.brace_count == 0 {
                    context.end_of_function();
                    self.state = PerlState::FunctionBody;
                }
            }
            _ => {}
        }
    }

    fn nested_call(&mut self, text: &str, context: &mut AnalysisContext) {
        match text {
            "sub" => {
                self.start_function(context, "<anonymous>");
                self.state = PerlState::NestedAnonSearch;
            }
            ")" => {
                self.paren_count -= 1;
                if self.paren_count == 0 {
                    self.state = PerlState::FunctionBody;
                }
            }
            "(" => self.paren_count += 1,
            _ => {}
        }
    }

    fn nested_anon_search(&mut self, text: &str) {
        match text {
            "{" => {
                self.brace_count += 1;
                self.state = PerlState::NestedAnonBody;
            }
            "(" => self.paren_count += 1,
            ")" => {
                self.paren_count -= 1;
                if self.paren_count == 0 {
                    self.state = PerlState::FunctionBody;
                }
            }
            _ => {}
        }
    }

    fn nested_anon_body(&mut self, text: &str, context: &mut AnalysisContext) {
        match text {
            "{" => self.brace_count += 1,
            "}" => {
                self.brace_count -= 1;
                if self.brace_count == 1 {
                    context.end_of_function();
                    self.state = PerlState::FunctionBody;
                }
            }
            _ => {}
        }
    }
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    PerlReader::new().run(tokens, context)
}

fn tokenize(source: &str) -> Vec<Token> {
    let cleaned = strip_perl_documentation(source);
    tokenize_perl(&cleaned)
}

fn strip_perl_documentation(source: &str) -> String {
    if !source.starts_with('=')
        && !source.contains("\n=")
        && !source.contains("__DATA__")
        && !source.contains("__END__")
    {
        return source.to_owned();
    }
    let mut out = String::with_capacity(source.len());
    let mut in_pod = false;
    let mut ended = false;
    for chunk in source.split_inclusive('\n') {
        let has_nl = chunk.ends_with('\n');
        let line = chunk.strip_suffix('\n').unwrap_or(chunk);
        let line_no_cr = line.strip_suffix('\r').unwrap_or(line);
        if ended {
            if has_nl {
                out.push('\n');
            }
            continue;
        }
        if in_pod {
            if is_pod_cut(line_no_cr) {
                in_pod = false;
            }
            if has_nl {
                out.push('\n');
            }
            continue;
        }
        if is_pod_start(line_no_cr) {
            in_pod = true;
            if has_nl {
                out.push('\n');
            }
            continue;
        }
        if is_data_or_end_marker(line_no_cr) {
            ended = true;
            if has_nl {
                out.push('\n');
            }
            continue;
        }
        out.push_str(chunk);
    }
    out
}

fn is_pod_start(line: &str) -> bool {
    let bytes = line.as_bytes();
    bytes.len() >= 2 && bytes[0] == b'=' && bytes[1].is_ascii_alphabetic()
}

fn is_pod_cut(line: &str) -> bool {
    if let Some(rest) = line.strip_prefix("=cut") {
        rest.is_empty()
            || !rest
                .as_bytes()
                .first()
                .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
    } else {
        false
    }
}

fn is_data_or_end_marker(line: &str) -> bool {
    let trimmed = line.trim_start_matches([' ', '\t']);
    for marker in ["__DATA__", "__END__"] {
        if let Some(rest) = trimmed.strip_prefix(marker) {
            if rest.is_empty()
                || !rest
                    .as_bytes()
                    .first()
                    .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
            {
                return true;
            }
        }
    }
    false
}
