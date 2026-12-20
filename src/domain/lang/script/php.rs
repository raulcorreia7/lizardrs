use crate::domain::context::AnalysisContext;
use crate::domain::lang::ReaderSpec;
use crate::domain::lang::brace::function_body_open;
use crate::domain::lang::common::{is_code, matching_delimiter, next_code, previous_code};
use crate::domain::lang::let_item::fold_into_enclosing_function;
use crate::lex::{Token, TokenizeOptions, tokenize_with_options};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["php"],
    language_names: &["php"],
    conditions: &[
        "if", "elseif", "for", "foreach", "while", "catch", "match", "&&", "||", "case", "?",
    ],
    tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

struct PendingFunction {
    name: String,
    open: usize,
    body_open: usize,
    parameters: Vec<String>,
    start_line: i64,
    closure: bool,
    group_depth: usize,
}

struct PhpAnalyzer<'a> {
    tokens: &'a [Token],
    context: &'a mut AnalysisContext,
    type_scopes: Vec<PhpTypeScope>,
    function_starts: Vec<PhpFunctionStart>,
    closures: Vec<PhpClosure>,
    pending: Option<PendingFunction>,
    awaiting_body: Option<usize>,
    bodyless_clear_forgive: bool,
    attribute_depth: usize,
    attribute_forgive: Option<bool>,
    attribute_open_pending: bool,
    attribute_function: bool,
}

impl<'a> PhpAnalyzer<'a> {
    fn new(tokens: &'a [Token], context: &'a mut AnalysisContext) -> Self {
        Self {
            tokens,
            context,
            type_scopes: php_type_scopes(tokens),
            function_starts: Vec::new(),
            closures: Vec::new(),
            pending: None,
            awaiting_body: None,
            bodyless_clear_forgive: false,
            attribute_depth: 0,
            attribute_forgive: None,
            attribute_open_pending: false,
            attribute_function: false,
        }
    }

    fn run(mut self) {
        for index in 0..self.tokens.len() {
            self.process(index);
        }
        let context = &mut *self.context;
        normalize_php_closures(context, self.tokens, &self.closures);
        normalize_php_functions(context, &self.type_scopes, &self.function_starts);
    }

    fn process(&mut self, index: usize) {
        let token = self.tokens[index].clone();
        self.begin_attribute(&token, index);
        self.prepare_declaration(&token, index);
        let hash_comment = token.is_comment() && token.text.starts_with('#');
        let processed = self.context.process_token_ref(&token);
        if hash_comment && processed.is_none() && !self.context.generated_code {
            self.context.add_nloc(i64::from(self.context.newline));
            self.context.newline = false;
            self.context.fileinfo.token_count += 1;
            self.context.current_function.token_count += 1;
        }
        self.end_attribute(&token);
        self.start_pending(index);
        self.finish_processed(index, processed.as_deref());
    }

    fn begin_attribute(&mut self, token: &Token, index: usize) {
        if token.text != "#" || self.attribute_depth != 0 {
            return;
        }
        let Some(next) = next_code(self.tokens, index + 1) else {
            return;
        };
        if self.tokens[next].text == "[" {
            self.attribute_forgive = Some(self.context.forgive);
            self.attribute_depth = 1;
            self.attribute_open_pending = true;
            if self.awaiting_body.is_some() {
                self.context.push_new_function("");
                self.context.pending_function = false;
                self.context.current_function.nloc = 0;
                self.context.current_function.token_count = 0;
                self.attribute_function = true;
            }
        }
    }

    fn prepare_declaration(&mut self, token: &Token, index: usize) {
        if token.text != "function" || token.member_name {
            return;
        }
        let forgive_before = self.context.forgive;
        let global_scope = self.context.current_function.name == "*global*";
        let declaration = php_declaration(self.tokens, index, self.context.current_line);
        self.bodyless_clear_forgive = declaration.is_none()
            && php_bodyless_declaration(self.tokens, index)
            && forgive_before
            && global_scope;
        self.pending = if declaration.as_ref().is_some_and(|declaration| {
            declaration.closure && self.context.current_function.name != "*global*"
        }) {
            None
        } else {
            declaration
        };
    }

    fn end_attribute(&mut self, token: &Token) {
        if self.attribute_depth == 0 {
            return;
        }
        match token.text.as_str() {
            "[" => self.open_attribute_bracket(),
            "]" => self.close_attribute_bracket(),
            _ => {}
        }
    }

    fn open_attribute_bracket(&mut self) {
        if self.attribute_open_pending {
            self.attribute_open_pending = false;
        } else {
            self.attribute_depth += 1;
        }
    }

    fn close_attribute_bracket(&mut self) {
        self.attribute_depth = self.attribute_depth.saturating_sub(1);
        if self.attribute_depth != 0 {
            return;
        }
        if self.attribute_function {
            fold_into_enclosing_function(self.context);
            self.attribute_function = false;
        }
        if let Some(forgive) = self.attribute_forgive.take() {
            self.context.forgive = forgive;
        }
    }

    fn start_pending(&mut self, index: usize) {
        if !self
            .pending
            .as_ref()
            .is_some_and(|declaration| declaration.open == index)
        {
            return;
        }
        let (start_line, body_open, closure, group_depth) = {
            let declaration = self.pending.as_ref().expect("pending PHP function");
            (
                declaration.start_line,
                declaration.body_open,
                declaration.closure,
                declaration.group_depth,
            )
        };
        let declaration = self.pending.take().expect("pending PHP function");
        let name = declaration.name;
        let parameters = declaration.parameters;
        self.function_starts.push(PhpFunctionStart {
            index,
            line: start_line,
            name: name.clone(),
            closure,
        });
        if closure {
            self.closures.push(PhpClosure {
                start_line,
                name: name.clone(),
                body_close: matching_delimiter(self.tokens, body_open, "{", "}"),
                group_depth,
            });
        }
        let actual_line = self.context.current_line;
        self.context.current_line = start_line;
        self.context.start_function(&name);
        self.context.current_line = actual_line;
        for parameter in parameters {
            if !self.context.current_function.full_parameters.is_empty() {
                self.context
                    .current_function
                    .full_parameters
                    .push(String::new());
            }
            self.context.parameter(&parameter, None);
        }
        self.awaiting_body = Some(body_open);
    }

    fn finish_processed(&mut self, index: usize, processed: Option<&Token>) {
        let Some(processed) = processed else {
            return;
        };
        match processed.text.as_str() {
            "{" => self.finish_body(index),
            "}" => self.finish_brace(),
            ";" => self.finish_semicolon(),
            _ => {}
        }
    }

    fn finish_body(&mut self, index: usize) {
        if self.awaiting_body == Some(index) {
            self.awaiting_body = None;
        } else {
            self.context.add_bare_nesting();
        }
    }

    fn finish_brace(&mut self) {
        if matches!(
            self.context.nesting_stack.last(),
            Some(crate::domain::context::Nesting::Function(_))
        ) {
            self.context.pending_function = false;
            self.context.nesting_stack.pop();
            self.context.end_of_function();
        } else {
            self.context.pop_nesting();
        }
    }

    fn finish_semicolon(&mut self) {
        self.pending = None;
        if self.attribute_depth == 0 {
            if self.bodyless_clear_forgive {
                self.context.forgive = false;
            }
            self.bodyless_clear_forgive = false;
        }
    }
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    PhpAnalyzer::new(&tokens, context).run();
    Ok(())
}

struct PhpClosure {
    start_line: i64,
    name: String,
    body_close: Option<usize>,
    group_depth: usize,
}

struct PhpTypeScope {
    name: String,
    start_line: i64,
    end_line: i64,
    start_index: usize,
    end_index: usize,
}

struct PhpOpenType {
    name: String,
    start_line: i64,
    start_index: usize,
}

struct PhpFunctionStart {
    index: usize,
    line: i64,
    name: String,
    closure: bool,
}

fn php_type_scopes(tokens: &[Token]) -> Vec<PhpTypeScope> {
    let mut scopes = Vec::new();
    let mut open_types: Vec<Option<PhpOpenType>> = Vec::new();
    let mut pending_type: Option<String> = None;
    let mut line = 1_i64;
    for (index, token) in tokens.iter().enumerate() {
        if matches!(token.text.as_str(), "class" | "trait")
            && !token.member_name
            && php_type_declaration(tokens, index)
        {
            pending_type = Some(
                next_code(tokens, index + 1)
                    .filter(|next| tokens[*next].text != "{")
                    .map(|next| tokens[next].text.clone())
                    .unwrap_or_default(),
            );
        }
        if token.is_code() && !token.in_string {
            match token.text.as_str() {
                "{" => {
                    open_types.push(pending_type.take().filter(|name| !name.is_empty()).map(
                        |name| PhpOpenType {
                            name,
                            start_line: line,
                            start_index: index,
                        },
                    ));
                }
                "}" => {
                    if let Some(Some(open)) = open_types.pop() {
                        scopes.push(PhpTypeScope {
                            name: open.name,
                            start_line: open.start_line,
                            end_line: line,
                            start_index: open.start_index,
                            end_index: index,
                        });
                    }
                }
                ";" => pending_type = None,
                _ => {}
            }
        }
        if token.is_newline() {
            line += 1;
        } else {
            line += token.newline_count();
        }
    }
    for open in open_types.into_iter().flatten() {
        scopes.push(PhpTypeScope {
            name: open.name,
            start_line: open.start_line,
            end_line: line,
            start_index: open.start_index,
            end_index: tokens.len(),
        });
    }
    scopes
}

fn php_type_declaration(tokens: &[Token], index: usize) -> bool {
    let Some(previous) = previous_code(tokens, index) else {
        return true;
    };
    !matches!(
        tokens[previous].text.as_str(),
        "::" | "->"
            | "?->"
            | "="
            | ","
            | "("
            | "["
            | "string"
            | "int"
            | "float"
            | "bool"
            | "array"
            | "object"
            | "mixed"
            | "callable"
            | "iterable"
    )
}

fn normalize_php_functions(
    context: &mut AnalysisContext,
    scopes: &[PhpTypeScope],
    starts: &[PhpFunctionStart],
) {
    for function in &mut context.fileinfo.function_list {
        function.top_nesting_level = 0;
        let start_index = starts.iter().find(|start| {
            start.line == function.start_line
                && (start.name == function.name
                    || function.name.ends_with(&format!(".{}", start.name))
                    || (start.closure && function.name == "(anonymous)"))
        });
        let Some(scope) = scopes
            .iter()
            .filter(|scope| {
                start_index.is_some_and(|start| {
                    scope.start_index < start.index && scope.end_index > start.index
                }) || (start_index.is_none()
                    && scope.start_line <= function.start_line
                    && scope.end_line >= function.end_line)
            })
            .min_by_key(|scope| scope.end_index - scope.start_index)
        else {
            continue;
        };
        let original = function.name.clone();
        let prefix = format!("{}::", scope.name);
        if original.starts_with(&prefix) {
            continue;
        }
        let qualified = format!("{prefix}{original}");
        if function.long_name.starts_with(&original) {
            function
                .long_name
                .replace_range(..original.len(), &qualified);
        } else {
            function.long_name = format!("{qualified}{}", function.long_name);
        }
        function.name = qualified;
    }
}

fn php_declaration(tokens: &[Token], keyword: usize, start_line: i64) -> Option<PendingFunction> {
    let mut name_index = next_code(tokens, keyword + 1)?;
    if tokens[name_index].text == "&" {
        name_index = next_code(tokens, name_index + 1)?;
    }
    if !is_code(&tokens[name_index]) {
        return None;
    }
    let (name, open, closure) = if tokens[name_index].text == "(" {
        (php_closure_name(tokens, keyword), name_index, true)
    } else {
        let open = next_code(tokens, name_index + 1)?;
        if tokens[open].text != "(" {
            return None;
        }
        (tokens[name_index].text.clone(), open, false)
    };
    if tokens[open].text != "(" {
        return None;
    }
    let close = matching_delimiter(tokens, open, "(", ")")?;
    let body_open = function_body_open(tokens, close)?;
    Some(PendingFunction {
        name,
        open,
        body_open,
        parameters: php_parameters(&tokens[open + 1..close]),
        start_line,
        closure,
        group_depth: if closure {
            php_closure_group_depth(tokens, keyword)
        } else {
            0
        },
    })
}

fn php_closure_group_depth(tokens: &[Token], keyword: usize) -> usize {
    let mut cursor = keyword;
    let mut nested = 0_usize;
    let mut depth = 0_usize;
    while let Some(previous) = previous_code(tokens, cursor) {
        match tokens[previous].text.as_str() {
            ")" => {
                nested += 1;
                cursor = previous;
            }
            "(" => {
                if nested > 0 {
                    nested -= 1;
                } else {
                    depth += 1;
                }
                cursor = previous;
            }
            "=" if nested == 0 => return depth,
            ";" | "{" | "}" | "," => return 0,
            _ => cursor = previous,
        }
    }
    0
}

fn normalize_php_closures(
    context: &mut AnalysisContext,
    tokens: &[Token],
    closures: &[PhpClosure],
) {
    let mut used = Vec::new();
    for closure in closures {
        let Some(body_close) = closure.body_close else {
            continue;
        };
        let Some((target, _)) =
            context
                .fileinfo
                .function_list
                .iter()
                .enumerate()
                .find(|(target, function)| {
                    !used.contains(target)
                        && function.start_line == closure.start_line
                        && function.name == closure.name
                })
        else {
            continue;
        };
        used.push(target);
        let mut cursor = body_close;
        for _ in 0..closure.group_depth {
            let Some(next) = next_code(tokens, cursor + 1) else {
                break;
            };
            if tokens[next].text == ")" {
                cursor = next;
            } else {
                break;
            }
        }
        let Some(next) = next_code(tokens, cursor + 1) else {
            continue;
        };
        let text = tokens[next].text.as_str();
        let continues = matches!(
            text,
            "(" | "["
                | "->"
                | "?->"
                | "::"
                | "?"
                | "?:"
                | "??"
                | "&&"
                | "||"
                | "=="
                | "==="
                | "!="
                | "!=="
                | "<"
                | ">"
                | "<="
                | ">="
                | "%"
                | "*"
                | "**"
                | "/"
                | "+"
                | "-"
                | "."
                | "&"
                | "|"
                | "^"
        ) || text.eq_ignore_ascii_case("instanceof");
        let word_operator = matches!(text.to_ascii_lowercase().as_str(), "and" | "or" | "xor");
        if !continues || word_operator {
            continue;
        }
        let function = &mut context.fileinfo.function_list[target];
        let original = function.name.clone();
        if function.long_name.starts_with(&original) {
            function
                .long_name
                .replace_range(..original.len(), "(anonymous)");
        }
        function.name = "(anonymous)".to_owned();
    }
}

fn php_bodyless_declaration(tokens: &[Token], keyword: usize) -> bool {
    let Some(mut name) = next_code(tokens, keyword + 1) else {
        return false;
    };
    if tokens[name].text == "&" {
        let Some(next) = next_code(tokens, name + 1) else {
            return false;
        };
        name = next;
    }
    let Some(open) = next_code(tokens, name + 1) else {
        return false;
    };
    if tokens[open].text != "(" {
        return false;
    }
    let Some(close) = matching_delimiter(tokens, open, "(", ")") else {
        return false;
    };
    function_body_open(tokens, close).is_none()
}

fn php_closure_name(tokens: &[Token], keyword: usize) -> String {
    let mut cursor = keyword;
    while let Some(previous) = previous_code(tokens, cursor) {
        match tokens[previous].text.as_str() {
            "&" => cursor = previous,
            _ if tokens[previous].text.eq_ignore_ascii_case("static") => cursor = previous,
            "=" => {
                return previous_code(tokens, previous)
                    .map(|target| tokens[target].text.clone())
                    .unwrap_or_else(|| "(anonymous)".to_owned());
            }
            "(" => {
                let callable = previous_code(tokens, previous).is_some_and(|before| {
                    tokens[before].text.chars().next().is_some_and(|character| {
                        character.is_alphanumeric() || matches!(character, '_' | '$' | ')' | ']')
                    })
                });
                if callable {
                    return "(anonymous)".to_owned();
                }
                cursor = previous;
            }
            _ => return "(anonymous)".to_owned(),
        }
    }
    "(anonymous)".to_owned()
}

fn php_parameters(tokens: &[Token]) -> Vec<String> {
    let mut result = Vec::new();
    let mut depth = 0usize;
    for token in tokens.iter().filter(|token| is_code(token)) {
        match token.text.as_str() {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 && token.text.starts_with('$') {
            result.push(token.text.clone());
        }
    }
    result
}

#[derive(Clone, Copy)]
enum PhpTagState {
    Code,
    SingleQuoted,
    DoubleQuoted,
    LineComment,
    BlockComment,
}

struct PhpScan {
    close: Option<usize>,
    heredocs: Vec<(usize, usize)>,
}

fn php_scan(source: &str) -> PhpScan {
    let mut scan = PhpScan {
        close: None,
        heredocs: Vec::new(),
    };
    let mut position = 0;
    let mut state = PhpTagState::Code;
    while position < source.len() {
        let rest = &source[position..];
        match state {
            PhpTagState::Code => {
                if rest.starts_with("?>") {
                    scan.close = Some(position);
                    return scan;
                }
                if rest.starts_with("<<<") {
                    if let Some(end) = php_heredoc_end(source, position) {
                        scan.heredocs.push((position, end));
                        position = end;
                    } else {
                        position = source.len();
                    }
                    continue;
                }
                if rest.starts_with("//") || (rest.starts_with('#') && !rest.starts_with("#[")) {
                    position += if rest.starts_with("//") { 2 } else { 1 };
                    state = PhpTagState::LineComment;
                    continue;
                }
                if rest.starts_with("/*") {
                    position += 2;
                    state = PhpTagState::BlockComment;
                    continue;
                }
                let character = rest.chars().next().expect("nonempty PHP source");
                position += character.len_utf8();
                state = match character {
                    '\'' => PhpTagState::SingleQuoted,
                    '"' => PhpTagState::DoubleQuoted,
                    _ => PhpTagState::Code,
                };
            }
            PhpTagState::SingleQuoted | PhpTagState::DoubleQuoted => {
                let quote = if matches!(state, PhpTagState::SingleQuoted) {
                    '\''
                } else {
                    '"'
                };
                let character = rest.chars().next().expect("nonempty PHP string");
                position += character.len_utf8();
                if character == '\\' && position < source.len() {
                    let escaped = source[position..]
                        .chars()
                        .next()
                        .expect("nonempty PHP escape");
                    position += escaped.len_utf8();
                } else if character == quote {
                    state = PhpTagState::Code;
                }
            }
            PhpTagState::LineComment => {
                if rest.starts_with("?>") {
                    scan.close = Some(position);
                    return scan;
                }
                let character = rest.chars().next().expect("nonempty PHP comment");
                position += character.len_utf8();
                if character == '\n' {
                    state = PhpTagState::Code;
                }
            }
            PhpTagState::BlockComment => {
                if rest.starts_with("*/") {
                    position += 2;
                    state = PhpTagState::Code;
                } else {
                    let character = rest.chars().next().expect("nonempty PHP comment");
                    position += character.len_utf8();
                }
            }
        }
    }
    scan
}

fn php_heredoc_end(source: &str, start: usize) -> Option<usize> {
    let rest = &source[start..];
    let mut cursor = 3;
    while cursor < rest.len() && matches!(rest.as_bytes()[cursor], b' ' | b'\t') {
        cursor += 1;
    }
    let quote = match rest.as_bytes().get(cursor) {
        Some(b'\'') => {
            cursor += 1;
            Some(b'\'')
        }
        Some(b'"') => {
            cursor += 1;
            Some(b'"')
        }
        _ => None,
    };
    let label_start = cursor;
    while cursor < rest.len()
        && (rest.as_bytes()[cursor].is_ascii_alphanumeric() || rest.as_bytes()[cursor] == b'_')
    {
        cursor += 1;
    }
    if cursor == label_start {
        return None;
    }
    let label = &rest[label_start..cursor];
    if quote.is_some() {
        if rest.as_bytes().get(cursor) != quote.as_ref() {
            return None;
        }
        cursor += 1;
    }
    while cursor < rest.len() && matches!(rest.as_bytes()[cursor], b' ' | b'\t') {
        cursor += 1;
    }
    if rest[cursor..].starts_with("\r\n") {
        cursor += 2;
    } else if rest[cursor..].starts_with('\n') {
        cursor += 1;
    } else {
        return None;
    }
    let mut line_start = cursor;
    while line_start <= rest.len() {
        let line_end = rest[line_start..]
            .find('\n')
            .map(|end| line_start + end)
            .unwrap_or(rest.len());
        let content = &rest[line_start..line_end];
        let indentation = content.len() - content.trim_start_matches([' ', '\t']).len();
        let candidate = &content[indentation..];
        if candidate.starts_with(label)
            && !candidate[label.len()..]
                .chars()
                .next()
                .is_some_and(|character| character.is_alphanumeric() || character == '_')
        {
            return Some(start + line_start + indentation + label.len());
        }
        if line_end == rest.len() {
            break;
        }
        line_start = line_end + 1;
    }
    None
}

fn tokenize_php_segment(segment: &str, options: TokenizeOptions) -> Vec<Token> {
    let protected = segment
        .contains("#[")
        .then(|| segment.replace("#[", "\u{1}["));
    let tokens = tokenize_with_options(protected.as_deref().unwrap_or(segment), options);
    if protected.is_some() {
        tokens
            .into_iter()
            .map(|mut token| {
                if token.text.contains('\u{1}') {
                    token.text = token.text.replace('\u{1}', "#");
                }
                token
            })
            .collect()
    } else {
        tokens
    }
}

fn tokenize_php_code(
    code: &str,
    options: TokenizeOptions,
    heredocs: &[(usize, usize)],
) -> Vec<Token> {
    let mut result = Vec::new();
    let mut cursor = 0;
    for &(start, end) in heredocs {
        if start < cursor {
            continue;
        }
        let mut segment = tokenize_php_segment(&code[cursor..start], options);
        if cursor > 0
            && let Some(first) = segment.first_mut()
        {
            first.space_before = code[..cursor]
                .chars()
                .next_back()
                .is_some_and(char::is_whitespace);
        }
        result.extend(segment);
        let mut token = Token::new(&code[start..end]);
        token.space_before = code[..start]
            .chars()
            .next_back()
            .is_some_and(char::is_whitespace);
        result.push(token);
        cursor = end;
    }
    let mut segment = tokenize_php_segment(&code[cursor..], options);
    if cursor > 0
        && let Some(first) = segment.first_mut()
    {
        first.space_before = code[..cursor]
            .chars()
            .next_back()
            .is_some_and(char::is_whitespace);
    }
    result.extend(segment);
    result
}

fn split_php_numeric_tokens(tokens: Vec<Token>) -> Vec<Token> {
    let mut result = Vec::new();
    for token in tokens {
        if !token.is_code()
            || !token
                .text
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_digit())
            || !token.text.contains('.')
        {
            result.push(token);
            continue;
        }
        let text = token.text.clone();
        let bytes = text.as_bytes();
        let mut start = 0;
        let mut index = 0;
        let mut first = true;
        let push_part = |part: &str, result: &mut Vec<Token>, first: &mut bool| {
            let mut part_token = Token::new(part);
            if *first {
                part_token.space_before = token.space_before;
                part_token.member_name = token.member_name;
                *first = false;
            }
            result.push(part_token);
        };
        while index < bytes.len() {
            if bytes[index] != b'.' {
                index += 1;
                continue;
            }
            if start < index {
                push_part(&text[start..index], &mut result, &mut first);
            }
            let dot_start = index;
            while index < bytes.len() && bytes[index] == b'.' {
                index += 1;
            }
            let dots = index - dot_start;
            let mut remaining = dots;
            while remaining >= 3 {
                push_part("...", &mut result, &mut first);
                remaining -= 3;
            }
            for _ in 0..remaining {
                push_part(".", &mut result, &mut first);
            }
            start = index;
        }
        if start < text.len() {
            push_part(&text[start..], &mut result, &mut first);
        }
        if first {
            result.push(token);
        }
    }
    result
}

fn tokenize(source: &str) -> Vec<Token> {
    let options = TokenizeOptions {
        hash_comments: true,
        macros: false,
        ..TokenizeOptions::default()
    };
    let mut result = Vec::new();
    let mut remaining = source;
    while let Some(open) = remaining.find("<?") {
        if open > 0 {
            result.push(Token::new(format!("\"{}\"", &remaining[..open])));
        }
        let after_open = &remaining[open + 2..];
        let code_start = after_open.strip_prefix("php").unwrap_or(after_open);
        let scan = php_scan(code_start);
        let code_end = scan.close;
        let (code, after_close) = match code_end {
            Some(end) => (&code_start[..end], &code_start[end + 2..]),
            None => (code_start, ""),
        };
        result.extend(tokenize_php_code(code, options, &scan.heredocs));
        if code_end.is_none() {
            remaining = "";
            break;
        }
        remaining = after_close;
    }
    if !remaining.is_empty() {
        result.push(Token::new(format!("\"{remaining}\"")));
    }
    preprocess_php(split_php_numeric_tokens(result))
}

fn preprocess_php(mut tokens: Vec<Token>) -> Vec<Token> {
    let significant: Vec<usize> = tokens
        .iter()
        .enumerate()
        .filter(|(_, token)| {
            token.is_code() && !token.is_whitespace() && !token.text.trim().is_empty()
        })
        .map(|(index, _)| index)
        .collect();
    for position in 0..significant.len() {
        let index = significant[position];
        if !matches!(
            tokens[index].text.as_str(),
            "if" | "elseif"
                | "else"
                | "for"
                | "foreach"
                | "while"
                | "do"
                | "try"
                | "catch"
                | "switch"
                | "finally"
                | "match"
                | "case"
                | "class"
                | "trait"
                | "use"
                | "function"
                | "break"
                | "continue"
                | "goto"
                | "&&"
                | "||"
                | "?"
        ) {
            continue;
        }
        let previous = position
            .checked_sub(1)
            .map(|previous| significant[previous]);
        let member_access = previous.is_some_and(|previous| {
            matches!(
                tokens[previous].text.as_str(),
                "->" | "?->" | "::" | "function"
            )
        });
        let named_argument = previous
            .is_some_and(|previous| matches!(tokens[previous].text.as_str(), "(" | ","))
            && significant
                .get(position + 1)
                .is_some_and(|next| tokens[*next].text == ":");
        if member_access || named_argument {
            tokens[index].member_name = true;
        }
    }
    tokens
}
