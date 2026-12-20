use crate::domain::context::AnalysisContext;
use crate::domain::lang::ReaderSpec;
use crate::lex::{Token, TokenKind};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["f70", "f90", "f95", "f03", "f08", "f", "for", "ftn", "fpp"],
    language_names: &["fortran"],
    conditions: &["if", "do", "case", ".and.", ".or."],
    tokenize,
    tokenize_with_filename: Some(tokenize_for_filename),
    conditions_case_insensitive: true,
    analyze,
};

const FREE_FORM_EXTS: &[&str] = &["f90", "f95", "f03", "f08"];

const FORTRAN_BLOCKS: &[&str] = &[
    "PROGRAM",
    "MODULE",
    "SUBMODULE",
    "SUBROUTINE",
    "FUNCTION",
    "TYPE",
    "INTERFACE",
    "BLOCK",
    "IF",
    "DO",
    "FORALL",
    "WHERE",
    "SELECT",
    "ASSOCIATE",
];

fn tokenize_for_filename(filename: &str, source: &str) -> Vec<Token> {
    let is_free_form = filename
        .rsplit_once('.')
        .is_some_and(|(_, ext)| FREE_FORM_EXTS.iter().any(|e| ext.eq_ignore_ascii_case(e)));
    if is_free_form {
        tokenize(source)
    } else {
        // Fixed-form Fortran: column-1 C/c/* starts a comment before quotes can open strings.
        let mut fixed = String::with_capacity(source.len());
        let mut at_line_start = true;
        for ch in source.chars() {
            if at_line_start && matches!(ch, 'C' | 'c' | '*') {
                fixed.push('!');
                at_line_start = false;
            } else {
                fixed.push(ch);
                at_line_start = ch == '\n';
            }
        }
        tokenize(&fixed)
    }
}

fn match_end_block(rest: &[u8]) -> Option<usize> {
    if rest.len() < 5 || !rest[..3].eq_ignore_ascii_case(b"END") {
        return None;
    }
    let mut k = 3;
    while k < rest.len() && (rest[k] == b' ' || rest[k] == b'\t') {
        k += 1;
    }
    for block in FORTRAN_BLOCKS {
        let b = block.as_bytes();
        if k + b.len() <= rest.len()
            && rest[k..k + b.len()].eq_ignore_ascii_case(b)
            && (k + b.len() == rest.len()
                || !(rest[k + b.len()].is_ascii_alphanumeric() || rest[k + b.len()] == b'_'))
        {
            return Some(k + b.len());
        }
    }
    None
}

fn match_two_word_horiz(rest: &[u8], first: &[u8], second: &[u8]) -> Option<usize> {
    if rest.len() <= first.len() + second.len() || !rest[..first.len()].eq_ignore_ascii_case(first)
    {
        return None;
    }
    let mut k = first.len();
    if rest[k] != b' ' && rest[k] != b'\t' {
        return None;
    }
    while k < rest.len() && (rest[k] == b' ' || rest[k] == b'\t') {
        k += 1;
    }
    let end = k + second.len();
    if end <= rest.len()
        && rest[k..end].eq_ignore_ascii_case(second)
        && (end == rest.len() || !(rest[end].is_ascii_alphanumeric() || rest[end] == b'_'))
    {
        Some(end)
    } else {
        None
    }
}

fn tokenize(source: &str) -> Vec<Token> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut result = Vec::with_capacity(len / 4);
    let mut i = 0;

    while i < len {
        let b = bytes[i];

        // Fortran comment: !... (supports \\\n continuations)
        if b == b'!' {
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len && bytes[i + 1] == b'\n' {
                    i += 2;
                } else if bytes[i] == b'\n' {
                    break;
                } else {
                    i += 1;
                }
            }
            result.push(Token::with_kind(&source[start..i], TokenKind::Comment));
            continue;
        }

        // Preprocessor directive: #... (supports \\\n continuations)
        if b == b'#' {
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len && bytes[i + 1] == b'\n' {
                    i += 2;
                } else if bytes[i] == b'\n' {
                    break;
                } else {
                    i += 1;
                }
            }
            result.push(Token::with_kind(&source[start..i], TokenKind::Preprocessor));
            continue;
        }

        // Fortran string concatenation operator // (not a comment!)
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            result.push(Token::new("//"));
            i += 2;
            continue;
        }

        // C-style block comment pattern from compiled_token_pattern (not a Fortran comment)
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            let start = i;
            let mut j = i + 2;
            let mut closed = false;
            while j + 1 < len {
                if bytes[j] == b'*' && bytes[j + 1] == b'/' {
                    j += 2;
                    closed = true;
                    break;
                }
                j += 1;
            }
            if closed {
                result.push(Token::new(&source[start..j]));
                i = j;
                continue;
            }
        }

        // Fortran quoted strings with doubled-quote escapes ('' or "")
        if b == b'\'' || b == b'"' {
            let quote = b;
            let start = i;
            let mut j = i + 1;
            let mut closed = false;
            while j < len {
                if bytes[j] == quote {
                    if j + 1 < len && bytes[j + 1] == quote {
                        j += 2;
                    } else {
                        j += 1;
                        closed = true;
                        break;
                    }
                } else {
                    j += 1;
                }
            }
            if closed {
                result.push(Token::new(&source[start..j]));
                i = j;
            } else {
                result.push(Token::new(&source[start..start + 1]));
                i = start + 1;
            }
            continue;
        }

        // .OR. and .AND. (case-insensitive)
        if b == b'.' {
            if i + 4 <= len && bytes[i..i + 4].eq_ignore_ascii_case(b".OR.") {
                result.push(Token::new(&source[i..i + 4]));
                i += 4;
                continue;
            }
            if i + 5 <= len && bytes[i..i + 5].eq_ignore_ascii_case(b".AND.") {
                result.push(Token::new(&source[i..i + 5]));
                i += 5;
                continue;
            }
        }

        if b == b'\\' && i + 1 < len && bytes[i + 1] == b'\n' {
            result.push(Token::new(&source[i..i + 2]));
            i += 2;
            continue;
        }

        if b == b'\n' {
            result.push(Token::newline());
            i += 1;
            continue;
        }

        if b == b' ' || b == b'\t' || b == b'\r' {
            let start = i;
            while i < len && (bytes[i] == b' ' || bytes[i] == b'\t' || bytes[i] == b'\r') {
                i += 1;
            }
            result.push(Token::with_kind(&source[start..i], TokenKind::Whitespace));
            continue;
        }

        // Multi-word Fortran keywords: ELSE IF, MODULE PROCEDURE, END[ \t]*<BLOCK>
        if b.is_ascii_alphabetic() {
            let rest = &bytes[i..];
            if let Some(mlen) = match_two_word_horiz(rest, b"ELSE", b"IF")
                .or_else(|| match_two_word_horiz(rest, b"MODULE", b"PROCEDURE"))
                .or_else(|| match_end_block(rest))
            {
                result.push(Token::new(&source[i..i + mlen]));
                i += mlen;
                continue;
            }
        }

        if b.is_ascii_alphanumeric() || b == b'_' {
            let start = i;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            result.push(Token::new(&source[start..i]));
            continue;
        }

        if let Some(sym_len) = match_combined_symbol(&bytes[i..]) {
            result.push(Token::new(&source[i..i + sym_len]));
            i += sym_len;
            continue;
        }

        let ch = source[i..].chars().next().expect("valid utf-8");
        let ch_len = ch.len_utf8();
        if ch.is_alphanumeric() {
            let start = i;
            i += ch_len;
            while i < len {
                let next = source[i..].chars().next().expect("valid utf-8");
                if next.is_alphanumeric() || next == '_' {
                    i += next.len_utf8();
                } else {
                    break;
                }
            }
            result.push(Token::new(&source[start..i]));
        } else if ch.is_whitespace() {
            result.push(Token::with_kind(&source[i..i + ch_len], TokenKind::Whitespace));
            i += ch_len;
        } else {
            result.push(Token::new(&source[i..i + ch_len]));
            i += ch_len;
        }
    }

    result
}

fn match_combined_symbol(rest: &[u8]) -> Option<usize> {
    if rest.len() >= 3 {
        match &rest[..3] {
            b"<<=" | b">>=" | b"===" | b"!==" | b"..." => return Some(3),
            _ => {}
        }
    }
    if rest.len() >= 2 {
        match &rest[..2] {
            b":=" | b"::" | b"**" | b"||" | b"&&" | b"==" | b"!=" | b"<=" | b">=" | b"->"
            | b"=>" | b"++" | b"--" | b"+=" | b"-=" | b"^=" | b"&=" | b"|=" => return Some(2),
            _ => {}
        }
    }
    None
}

fn is_same_line_ignore(token: &str) -> bool {
    token.eq_ignore_ascii_case("SAVE") || token.eq_ignore_ascii_case("DATA")
}

fn is_ignore_next(token: &str) -> bool {
    token == "%" || token == "::" || is_same_line_ignore(token)
}

fn is_ignore_var(token: &str) -> bool {
    token.eq_ignore_ascii_case("INTEGER")
        || token.eq_ignore_ascii_case("REAL")
        || token.eq_ignore_ascii_case("COMPLEX")
        || token.eq_ignore_ascii_case("LOGICAL")
        || token.eq_ignore_ascii_case("CHARACTER")
}

fn is_reset_state(token: &str) -> bool {
    token.eq_ignore_ascii_case("RECURSIVE") || token.eq_ignore_ascii_case("ELEMENTAL")
}

fn is_func_kw(token: &str) -> bool {
    token.eq_ignore_ascii_case("SUBROUTINE") || token.eq_ignore_ascii_case("FUNCTION")
}

fn is_nesting_kw(token: &str) -> bool {
    token.eq_ignore_ascii_case("SELECT")
        || token.eq_ignore_ascii_case("INTERFACE")
        || token.eq_ignore_ascii_case("ASSOCIATE")
}

fn is_procedure_kw(token: &str) -> bool {
    token.eq_ignore_ascii_case("PROCEDURE")
        || match_two_word_horiz(token.as_bytes(), b"MODULE", b"PROCEDURE") == Some(token.len())
}

fn is_end_token(token: &str) -> bool {
    token.eq_ignore_ascii_case("END") || match_end_block(token.as_bytes()) == Some(token.len())
}

fn is_else_if_token(token: &str) -> bool {
    token.eq_ignore_ascii_case("ELSEIF")
        || match_two_word_horiz(token.as_bytes(), b"ELSE", b"IF") == Some(token.len())
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum State {
    Global,
    IgnoreNext,
    IgnoreVar,
    IgnoreExpr { depth: usize },
    FunctionName,
    FunctionHasParam,
    FunctionParams { depth: usize },
    FunctionFinish,
    Namespace,
    Module,
    ModuleOrProcedure,
    Procedure,
    Type,
    TypeIs(String),
    If,
    IfCond { depth: usize },
    IfThen,
    WhereOrForall,
    AssignmentHeader { depth: usize },
    AssignmentBody,
    Block,
    IgnoreIfLabel,
}

struct FortranMachine {
    state: State,
    last_token: Option<String>,
    in_interface: bool,
    header_line: i64,
    header_continued: bool,
}

impl FortranMachine {
    fn new() -> Self {
        Self {
            state: State::Global,
            last_token: None,
            in_interface: false,
            header_line: 0,
            header_continued: false,
        }
    }

    fn restart_new_function(context: &mut AnalysisContext, name: &str) {
        context.try_new_function(name);
        context.confirm_new_function();
    }

    fn step(&mut self, token: &str, was_newline: bool, context: &mut AnalysisContext) {
        loop {
            match self.state.clone() {
                State::Global => {
                    if is_ignore_next(token) {
                        self.state = State::IgnoreNext;
                    } else if is_ignore_var(token) {
                        self.state = State::IgnoreVar;
                    } else if token == "(" {
                        self.state = State::IgnoreExpr { depth: 0 };
                        continue;
                    } else if is_reset_state(token) {
                        self.state = State::Global;
                    } else if is_func_kw(token) {
                        self.state = State::FunctionName;
                    } else if token.eq_ignore_ascii_case("PROGRAM") {
                        self.state = State::Namespace;
                    } else if token.eq_ignore_ascii_case("MODULE") {
                        self.state = State::ModuleOrProcedure;
                    } else if token.eq_ignore_ascii_case("SUBMODULE") {
                        self.state = State::Module;
                        continue;
                    } else if token.eq_ignore_ascii_case("TYPE") {
                        self.state = State::Type;
                    } else if token.eq_ignore_ascii_case("IF") {
                        self.state = State::If;
                    } else if token.eq_ignore_ascii_case("WHERE")
                        || token.eq_ignore_ascii_case("FORALL")
                    {
                        self.state = State::WhereOrForall;
                    } else if token.eq_ignore_ascii_case("BLOCK")
                        && (was_newline
                            || matches!(self.last_token.as_deref(), Some(":") | Some(";")))
                    {
                        self.state = State::Block;
                    } else if token.eq_ignore_ascii_case("DO") {
                        self.state = State::IgnoreIfLabel;
                    } else if is_nesting_kw(token) {
                        context.add_bare_nesting();
                        if token.eq_ignore_ascii_case("INTERFACE") {
                            self.in_interface = true;
                        }
                    } else if token.eq_ignore_ascii_case("ELSE") {
                        context.pop_nesting();
                        context.add_bare_nesting();
                    } else if is_else_if_token(token) {
                        context.pop_nesting();
                        context.add_condition(1);
                        self.state = State::If;
                    } else if is_end_token(token) {
                        let compact: String = token
                            .chars()
                            .filter(|c| !c.is_whitespace())
                            .map(|c| c.to_ascii_uppercase())
                            .collect();
                        if compact.starts_with("ENDINTERFACE") {
                            self.in_interface = false;
                        }
                        context.pop_nesting();
                    }
                    return;
                }
                State::IgnoreNext => {
                    let prev_same_line = self
                        .last_token
                        .as_deref()
                        .is_some_and(is_same_line_ignore);
                    self.state = State::Global;
                    if prev_same_line && was_newline {
                        continue;
                    }
                    return;
                }
                State::IgnoreVar => {
                    self.state = State::Global;
                    if is_func_kw(token) {
                        continue;
                    }
                    return;
                }
                State::IgnoreExpr { mut depth } => {
                    if token == "(" {
                        depth += 1;
                    } else if token == ")" {
                        depth = depth.saturating_sub(1);
                    }
                    self.state = if depth == 0 {
                        State::Global
                    } else {
                        State::IgnoreExpr { depth }
                    };
                    return;
                }
                State::FunctionName => {
                    Self::restart_new_function(context, token);
                    context.add_to_long_name("(");
                    self.state = State::FunctionHasParam;
                    return;
                }
                State::FunctionHasParam => {
                    if token == "(" {
                        self.state = State::FunctionParams { depth: 0 };
                        continue;
                    }
                    self.state = State::FunctionFinish;
                    continue;
                }
                State::FunctionParams { mut depth } => {
                    if token == "(" {
                        depth += 1;
                    } else if token == ")" {
                        depth = depth.saturating_sub(1);
                    } else {
                        context.parameter(token, None);
                    }
                    self.state = if depth == 0 {
                        State::FunctionFinish
                    } else {
                        State::FunctionParams { depth }
                    };
                    return;
                }
                State::FunctionFinish => {
                    context.add_to_long_name(" )");
                    context.add_bare_nesting();
                    self.state = State::Global;
                    continue;
                }
                State::Namespace => {
                    context.add_namespace(token);
                    self.state = State::Global;
                    return;
                }
                State::Module => {
                    if is_func_kw(token) {
                        self.state = State::FunctionName;
                        return;
                    }
                    if is_procedure_kw(token) {
                        self.state = State::Procedure;
                        return;
                    }
                    self.state = State::Namespace;
                    continue;
                }
                State::ModuleOrProcedure => {
                    if token.eq_ignore_ascii_case("PROCEDURE") {
                        self.state = State::Procedure;
                        return;
                    }
                    self.state = State::Module;
                    continue;
                }
                State::Procedure => {
                    Self::restart_new_function(context, token);
                    context.add_bare_nesting();
                    self.state = State::Global;
                    return;
                }
                State::Type => {
                    if token.eq_ignore_ascii_case("IS") {
                        self.state = State::TypeIs(token.to_owned());
                        return;
                    }
                    if token == ","
                        || token == "::"
                        || token.chars().next().is_some_and(char::is_alphabetic)
                    {
                        self.state = State::Namespace;
                        continue;
                    }
                    self.state = State::Global;
                    continue;
                }
                State::TypeIs(type_name) => {
                    if token == "&" {
                        return;
                    }
                    if token != "(" {
                        context.add_namespace(&type_name);
                    }
                    self.state = State::Global;
                    continue;
                }
                State::If => {
                    if token == "(" {
                        self.state = State::IfCond { depth: 0 };
                        continue;
                    }
                    self.state = State::Global;
                    continue;
                }
                State::IfCond { mut depth } => {
                    if token == "(" {
                        depth += 1;
                    } else if token == ")" {
                        depth = depth.saturating_sub(1);
                    }
                    self.state = if depth == 0 {
                        State::IfThen
                    } else {
                        State::IfCond { depth }
                    };
                    return;
                }
                State::IfThen => {
                    self.state = State::Global;
                    if token.eq_ignore_ascii_case("THEN") {
                        context.add_bare_nesting();
                        return;
                    }
                    continue;
                }
                State::WhereOrForall => {
                    if token == "&" {
                        return;
                    }
                    if token == "(" {
                        self.state = State::AssignmentHeader { depth: 0 };
                        continue;
                    }
                    self.state = State::Global;
                    continue;
                }
                State::AssignmentHeader { mut depth } => {
                    self.header_line = context.current_line;
                    self.header_continued = false;
                    if token == "(" {
                        depth += 1;
                    } else if token == ")" {
                        depth = depth.saturating_sub(1);
                    }
                    self.state = if depth == 0 {
                        State::AssignmentBody
                    } else {
                        State::AssignmentHeader { depth }
                    };
                    return;
                }
                State::AssignmentBody => {
                    if token == "&" {
                        self.header_continued = true;
                        return;
                    }
                    if token == ";"
                        || (context.current_line > self.header_line && !self.header_continued)
                    {
                        context.add_bare_nesting();
                    }
                    self.state = State::Global;
                    continue;
                }
                State::Block => {
                    let block_data = !was_newline && token.eq_ignore_ascii_case("DATA");
                    if was_newline || token == ";" || block_data {
                        context.add_bare_nesting();
                    }
                    self.state = State::Global;
                    if block_data {
                        return;
                    }
                    continue;
                }
                State::IgnoreIfLabel => {
                    self.state = State::Global;
                    if token.chars().all(|c| c.is_ascii_digit()) {
                        return;
                    }
                    context.add_bare_nesting();
                    continue;
                }
            }
        }
    }
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut machine = FortranMachine::new();
    let mut macro_depth: usize = 0;

    for token in tokens {
        if token.kind == TokenKind::Preprocessor {
            let after_hash = token.text.strip_prefix('#').unwrap_or("").trim_start();
            let dir_end = after_hash
                .find(|c: char| !c.is_alphanumeric() && c != '_')
                .unwrap_or(after_hash.len());
            let directive = &after_hash[..dir_end];
            if directive.eq_ignore_ascii_case("if")
                || directive.eq_ignore_ascii_case("ifdef")
                || directive.eq_ignore_ascii_case("ifndef")
                || directive.eq_ignore_ascii_case("elif")
            {
                context.add_condition(1);
            }
            if macro_depth > 0 {
                if directive.eq_ignore_ascii_case("if")
                    || directive.eq_ignore_ascii_case("ifdef")
                    || directive.eq_ignore_ascii_case("ifndef")
                {
                    macro_depth += 1;
                } else if directive.eq_ignore_ascii_case("endif") {
                    macro_depth -= 1;
                }
            } else if directive.eq_ignore_ascii_case("else")
                || directive.eq_ignore_ascii_case("elif")
            {
                macro_depth += 1;
            }
            // Note: in Python FortranReader.preprocess, macro tokens are consumed (not yielded),
            // so newlines inside multiline macro continuations aren't yielded either; only code lines count.
            continue;
        }

        let was_newline = context.newline;
        let Some(processed) = context.process_token_ref(&token) else {
            continue;
        };
        if macro_depth == 0 {
            let text = processed.text.as_str();
            machine.step(text, was_newline, context);
            machine.last_token = Some(text.to_owned());
        }
    }
    Ok(())
}
