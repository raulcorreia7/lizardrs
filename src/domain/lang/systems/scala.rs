use crate::domain::lang::let_item::fold_into_enclosing_function;
use crate::domain::context::AnalysisContext;
use crate::domain::lang::ReaderSpec;
use crate::lex::{Token, TokenKind};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["scala"],
    language_names: &["scala"],
    conditions: &["if", "for", "while", "catch", "do", "&&", "||", "case"],
    tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

fn is_scala_op_char(b: u8) -> bool {
    matches!(
        b,
        b'!' | b'#'
            | b'%'
            | b'&'
            | b'*'
            | b'+'
            | b'-'
            | b'/'
            | b':'
            | b'<'
            | b'='
            | b'>'
            | b'?'
            | b'@'
            | b'\\'
            | b'^'
            | b'|'
            | b'~'
    )
}

fn is_scala_ident_start(ch: char) -> bool {
    (ch.is_alphabetic() || ch == '_' || ch == '$') && !ch.is_ascii_digit()
}

fn is_scala_ident_part(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '$'
}

fn has_quoted_macro_arg(source: &str) -> bool {
    if !source.contains("${") {
        return false;
    }
    let bytes = source.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] == b'\'' && i + 1 < bytes.len() {
            let ch = source[i + 1..].chars().next().unwrap_or(' ');
            if is_scala_ident_start(ch) {
                let mut j = i + 1 + ch.len_utf8();
                while j < bytes.len() {
                    let next = source[j..].chars().next().unwrap_or(' ');
                    if is_scala_ident_part(next) {
                        j += next.len_utf8();
                    } else {
                        break;
                    }
                }
                if j >= bytes.len() || bytes[j] != b'\'' {
                    return true;
                }
            }
        }
    }
    false
}

fn match_scala_signature_op(bytes: &[u8], i: usize) -> Option<usize> {
    let len = bytes.len();
    // =:=, <:<, =>>, ?=>
    if i + 3 <= len && matches!(&bytes[i..i + 3], b"=:=" | b"<:<" | b"=>>" | b"?=>") {
        return Some(3);
    }
    // #op...
    if bytes[i] == b'#' && i + 1 < len && is_scala_op_char(bytes[i + 1]) {
        let mut j = i + 1;
        while j < len && is_scala_op_char(bytes[j]) {
            if bytes[j] == b'/' && j + 1 < len && (bytes[j + 1] == b'/' || bytes[j + 1] == b'*') {
                break;
            }
            j += 1;
        }
        if j > i + 1 {
            return Some(j - i);
        }
    }
    None
}

fn tokenize(source: &str) -> Vec<Token> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let quoted_macro = has_quoted_macro_arg(source);
    let mut result = Vec::with_capacity(len / 4);
    let mut i = 0;

    while i < len {
        let b = bytes[i];

        // Block comment /* ... */
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = if i + 1 < len { i + 2 } else { len };
            result.push(Token::with_kind(&source[start..i], TokenKind::Comment));
            continue;
        }

        // Line comment // ...
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            let start = i;
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            result.push(Token::with_kind(&source[start..i], TokenKind::Comment));
            continue;
        }

        // Triple-quoted string: """.*?(?!")""" (handles trailing extra quotes like `""""`!)
        if b == b'"' && i + 2 < len && bytes[i + 1] == b'"' && bytes[i + 2] == b'"' {
            let start = i;
            let mut j = i + 3;
            let mut closed = false;
            while j + 2 < len {
                if bytes[j] == b'"' && bytes[j + 1] == b'"' && bytes[j + 2] == b'"' {
                    j += 3;
                    while j < len && bytes[j] == b'"' {
                        j += 1;
                    }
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

        // Common separators
        if matches!(b, b'(' | b')' | b'{' | b'}' | b'[' | b']' | b',' | b';') {
            result.push(Token::new(&source[i..i + 1]));
            i += 1;
            continue;
        }

        // Backtick-quoted identifier `...` (single line)
        if b == b'`' {
            let start = i;
            let mut j = i + 1;
            let mut closed = false;
            while j < len && bytes[j] != b'\r' && bytes[j] != b'\n' {
                if bytes[j] == b'`' {
                    j += 1;
                    closed = true;
                    break;
                }
                j += 1;
            }
            if closed && j > start + 2 {
                result.push(Token::new(&source[start..j]));
                i = j;
                continue;
            }
        }

        // Scala signature operators: =:=, <:<, =>>, ?=>, #op
        if let Some(op_len) = match_scala_signature_op(bytes, i) {
            result.push(Token::new(&source[i..i + op_len]));
            i += op_len;
            continue;
        }

        // Scala 3 quoted macro argument `'ident` or `'{` / `'[`
        if quoted_macro && b == b'\'' {
            if i + 1 < len {
                let next_b = bytes[i + 1];
                if (next_b == b'{' || next_b == b'[')
                    && (i + 2 >= len || bytes[i + 2] != b'\'')
                {
                    result.push(Token::new("'"));
                    i += 1;
                    continue;
                }
                let ch = source[i + 1..].chars().next().unwrap_or(' ');
                if is_scala_ident_start(ch) {
                    let mut j = i + 1 + ch.len_utf8();
                    while j < len {
                        let nc = source[j..].chars().next().unwrap_or(' ');
                        if is_scala_ident_part(nc) {
                            j += nc.len_utf8();
                        } else {
                            break;
                        }
                    }
                    if j >= len || bytes[j] != b'\'' {
                        result.push(Token::new(&source[i..j]));
                        i = j;
                        continue;
                    }
                }
            }
        }

        // Quoted string "..." or char '...'
        if b == b'"' || b == b'\'' {
            let q = b;
            let start = i;
            let mut j = i + 1;
            let mut closed = false;
            while j < len {
                if bytes[j] == b'\\' && j + 1 < len {
                    j += 2;
                } else if bytes[j] == q {
                    j += 1;
                    closed = true;
                    break;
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

        // Identifier optionally ending with `_<ops>` (e.g. `is_<:`, `unary_!`, `foo_=`)
        let first_ch = source[i..].chars().next().expect("valid utf-8");
        if is_scala_ident_start(first_ch) {
            let start = i;
            let mut j = i + first_ch.len_utf8();
            while j < len {
                let nc = source[j..].chars().next().expect("valid utf-8");
                if is_scala_ident_part(nc) {
                    j += nc.len_utf8();
                } else {
                    break;
                }
            }
            // Check for `_<op+>` suffix right after identifier ending with `_`
            if j >= start + 2 && bytes[j - 1] == b'_' && j < len && is_scala_op_char(bytes[j]) {
                let op_start = j;
                while j < len && is_scala_op_char(bytes[j]) {
                    if bytes[j] == b'/'
                        && j + 1 < len
                        && (bytes[j + 1] == b'/' || bytes[j + 1] == b'*')
                    {
                        break;
                    }
                    j += 1;
                }
                if j > op_start {
                    result.push(Token::new(&source[start..j]));
                    i = j;
                    continue;
                }
            }
            // Note: Python `\w+` does NOT include `$` unless part of `_SIGNATURE_TOKENS`;
            // re-slice plain `\w+` if no `_op` suffix matched and `$` was encountered.
            let mut w_end = i;
            while w_end < len {
                let nc = source[w_end..].chars().next().expect("valid utf-8");
                if nc.is_alphanumeric() || nc == '_' {
                    w_end += nc.len_utf8();
                } else {
                    break;
                }
            }
            if w_end > i {
                result.push(Token::new(&source[start..w_end]));
                i = w_end;
                continue;
            }
        }

        if b.is_ascii_digit() {
            let start = i;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            result.push(Token::new(&source[start..i]));
            continue;
        }

        if b == b'\\' && i + 1 < len && bytes[i + 1] == b'\n' {
            result.push(Token::new(&source[i..i + 2]));
            i += 2;
            continue;
        }

        if let Some(sym_len) = match_combined_symbol(&bytes[i..]) {
            result.push(Token::new(&source[i..i + sym_len]));
            i += sym_len;
            continue;
        }

        let ch_len = first_ch.len_utf8();
        result.push(Token::new(&source[i..i + ch_len]));
        i += ch_len;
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

fn is_scala_keyword_for_member(tok: &str) -> bool {
    matches!(
        tok,
        "if" | "else"
            | "for"
            | "foreach"
            | "while"
            | "catch"
            | "do"
            | "case"
            | "switch"
            | "match"
            | "try"
            | "finally"
            | "break"
            | "continue"
            | "return"
            | "goto"
            | "yield"
    )
}

fn is_identifier(tok: &str) -> bool {
    let mut chars = tok.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_alphabetic() || first == '_') && chars.all(|c| c.is_alphanumeric() || c == '_')
}

fn is_decimal(tok: &str) -> bool {
    !tok.is_empty() && tok.chars().all(|c| c.is_ascii_digit())
}

fn continues_from_line_start(token: &str) -> bool {
    matches!(
        token,
        "." | "{" | "else" | "catch" | "finally" | "match" | "with" | "yield"
    )
}

fn continues_at_line_end(token: &str) -> bool {
    matches!(
        token,
        "&&" | "||"
            | "+"
            | "-"
            | "*"
            | "/"
            | "%"
            | "++"
            | "::"
            | "=="
            | "!="
            | "=>"
            | "<="
            | ">="
            | "<"
            | "|"
            | "&"
            | "^"
            | "->"
            | "="
            | "+="
            | "-="
            | ":"
            | ","
            | "."
            | "else"
            | "then"
            | "do"
            | "yield"
            | "try"
            | "finally"
            | "match"
            | "catch"
            | "new"
            | "throw"
    )
}

fn is_declaration_end(token: &str) -> bool {
    matches!(
        token,
        ";" | "}" | "def" | "val" | "var" | "class" | "object" | "trait" | "import"
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum State {
    Global,
    FuncName,
    ExpectFuncDec,
    SkipTypeParams { depth: usize },
    FirstParam,
    FuncParams,
    ExpectFuncImpl,
    ReadResultType,
    ExpectFuncBody,
    FuncBody,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FrameCallback {
    None,
    EndFunction,
    ReopenBody,
}

struct Frame {
    state: State,
    callback: FrameCallback,
    brackets: isize,
    using_clause: bool,
    named_param: bool,
    type_complete: bool,
    parameter: Vec<String>,
    conditions: Vec<(isize, &'static str)>,
    after_condition: Option<&'static str>,
    open_dos: usize,
    last_token: Option<String>,
    previous: Option<String>,
}

impl Frame {
    fn new(callback: FrameCallback) -> Self {
        Self {
            state: State::Global,
            callback,
            brackets: 0,
            using_clause: false,
            named_param: false,
            type_complete: false,
            parameter: Vec::new(),
            conditions: Vec::new(),
            after_condition: None,
            open_dos: 0,
            last_token: None,
            previous: None,
        }
    }

    fn continues_on(&self, token: &str, after_blank_line: bool) -> bool {
        let last = self.last_token.as_deref().unwrap_or("");
        if continues_from_line_start(token) {
            return !(token == "{" && (after_blank_line || last == "}"));
        }
        if self.previous.as_deref() != Some(".")
            && (continues_at_line_end(last) || last.starts_with('#'))
        {
            return true;
        }
        if last == ">" && self.previous.as_deref() == Some(">") {
            return true;
        }
        if matches!(last, ")" | "}") && self.after_condition.is_some() {
            return true;
        }
        token == "while" && self.open_dos > 0
    }
}

fn abandon_bodyless(stack: &mut Vec<Frame>, token: Option<&str>, context: &mut AnalysisContext) {
    context.abandon_declaration();
    fold_into_enclosing_function(context);
    context.current_function.nloc -= 1;
    context.current_function.token_count -= 1;
    if let Some(frame) = stack.last_mut() {
        frame.state = State::Global;
    }
    if let Some(tok) = token {
        step(stack, tok, context);
    }
}

fn finish_parameter(frame: &mut Frame, context: &mut AnalysisContext) {
    let had_params = !context.current_function.full_parameters.is_empty();
    if had_params {
        context.parameter(",", None);
    }
    let joined = frame.parameter.join(" ");
    context.parameter(&joined, None);
    if frame.using_clause && !frame.named_param {
        if let Some(last) = context.current_function.full_parameters.last_mut() {
            *last = "()".to_owned();
        }
    }
    frame.named_param = false;
    frame.parameter.clear();
}

fn end_body_before_line(
    stack: &mut Vec<Frame>,
    token: &str,
    after_blank_line: bool,
    context: &mut AnalysisContext,
) {
    let Some(frame) = stack.last() else {
        return;
    };
    if frame.brackets > 0 {
        return;
    }
    match frame.state {
        State::ReadResultType => {
            if frame.type_complete
                && is_identifier(token)
                && !matches!(token, "with" | "match" | "forSome")
            {
                abandon_bodyless(stack, None, context);
            }
        }
        State::FuncBody => {
            if !frame.continues_on(token, after_blank_line) {
                context.end_of_function();
                if let Some(f) = stack.last_mut() {
                    f.state = State::Global;
                }
            }
        }
        _ => {}
    }
}

fn pop_frame(stack: &mut Vec<Frame>, context: &mut AnalysisContext) {
    if stack.len() <= 1 {
        return;
    }
    let popped = stack.pop().expect("frame");
    match popped.callback {
        FrameCallback::None => {}
        FrameCallback::EndFunction => {
            context.end_of_function();
            if let Some(parent) = stack.last_mut() {
                parent.state = State::Global;
            }
        }
        FrameCallback::ReopenBody => {
            if let Some(parent) = stack.last_mut() {
                parent.after_condition = if parent.previous.as_deref() == Some("for") {
                    Some("for")
                } else {
                    None
                };
            }
        }
    }
}

fn step(stack: &mut Vec<Frame>, token: &str, context: &mut AnalysisContext) {
    loop {
        let state = stack
            .last()
            .map(|f| f.state.clone())
            .unwrap_or(State::Global);
        match state {
            State::Global => {
                match token {
                    "def" => {
                        context.push_new_function("");
                        stack.last_mut().expect("frame").state = State::FuncName;
                    }
                    "{" => {
                        stack.push(Frame::new(FrameCallback::None));
                    }
                    "}" => {
                        pop_frame(stack, context);
                    }
                    _ => {}
                }
                return;
            }
            State::FuncName => {
                if token.starts_with('`') && token.len() > 2 && token.ends_with('`') {
                    let unquoted = &token[1..token.len() - 1];
                    context.current_function.name.push_str(unquoted);
                    context.current_function.long_name.push_str(unquoted);
                    stack.last_mut().expect("frame").state = State::ExpectFuncDec;
                    return;
                }
                if token == "`" {
                    return;
                }
                if token == "{" {
                    stack.last_mut().expect("frame").state = State::ExpectFuncImpl;
                    continue;
                }
                context.current_function.name.push_str(token);
                context.current_function.long_name.push_str(token);
                stack.last_mut().expect("frame").state = State::ExpectFuncDec;
                return;
            }
            State::ExpectFuncDec => {
                if token == "(" {
                    let frame = stack.last_mut().expect("frame");
                    frame.brackets = 1;
                    frame.state = State::FirstParam;
                    return;
                }
                if token == "[" {
                    stack.last_mut().expect("frame").state = State::SkipTypeParams { depth: 0 };
                    continue;
                }
                abandon_bodyless(stack, Some(token), context);
                return;
            }
            State::SkipTypeParams { mut depth } => {
                if token == "[" {
                    depth += 1;
                } else if token == "]" {
                    depth = depth.saturating_sub(1);
                }
                stack.last_mut().expect("frame").state = if depth == 0 {
                    State::ExpectFuncDec
                } else {
                    State::SkipTypeParams { depth }
                };
                return;
            }
            State::FirstParam => {
                let frame = stack.last_mut().expect("frame");
                frame.using_clause = token == "using";
                frame.named_param = false;
                frame.parameter.clear();
                frame.state = State::FuncParams;
                continue;
            }
            State::FuncParams => {
                let frame = stack.last_mut().expect("frame");
                if frame.brackets == 1 && (token == "," || token == ")") {
                    if !frame.parameter.is_empty() {
                        finish_parameter(frame, context);
                    }
                    if token == ")" {
                        frame.brackets = 0;
                        frame.state = State::ExpectFuncImpl;
                    }
                    return;
                }
                if token == ":" && frame.brackets == 1 {
                    frame.named_param = true;
                } else if matches!(token, "(" | "[" | "{") {
                    frame.brackets += 1;
                } else if matches!(token, ")" | "]" | "}") {
                    frame.brackets -= 1;
                }
                frame.parameter.push(token.to_owned());
                return;
            }
            State::ExpectFuncImpl => {
                if token == "(" {
                    stack.last_mut().expect("frame").state = State::ExpectFuncDec;
                    continue;
                }
                if token == "{" {
                    stack.push(Frame::new(FrameCallback::EndFunction));
                    return;
                }
                let frame = stack.last_mut().expect("frame");
                frame.type_complete = false;
                frame.state = State::ReadResultType;
                continue;
            }
            State::ReadResultType => {
                let frame = stack.last_mut().expect("frame");
                if matches!(token, "(" | "[" | "{") {
                    frame.brackets += 1;
                    return;
                }
                if frame.brackets > 0 {
                    if matches!(token, ")" | "]" | "}") {
                        frame.brackets -= 1;
                        frame.type_complete = true;
                    }
                    return;
                }
                if token == "=" {
                    frame.state = State::ExpectFuncBody;
                    return;
                }
                let is_end = is_declaration_end(token)
                    || (token == "type" && frame.last_token.as_deref() != Some("."));
                if is_end {
                    abandon_bodyless(stack, Some(token), context);
                    return;
                }
                frame.type_complete = !frame.type_complete
                    && (is_identifier(token) || token.starts_with('`') || is_decimal(token));
                return;
            }
            State::ExpectFuncBody => {
                let frame = stack.last_mut().expect("frame");
                frame.brackets = 0;
                frame.conditions.clear();
                frame.open_dos = 0;
                frame.state = State::FuncBody;
                continue;
            }
            State::FuncBody => {
                let frame = stack.last_mut().expect("frame");
                frame.previous = frame.last_token.clone();
                if token == "{" {
                    stack.push(Frame::new(FrameCallback::ReopenBody));
                    return;
                }
                if token == "(" || token == "[" {
                    if let Some(last) = frame.last_token.as_deref() {
                        let kw = match last {
                            "if" => Some("if"),
                            "while" => Some("while"),
                            "for" => Some("for"),
                            _ => None,
                        };
                        if let Some(kw) = kw {
                            if kw == "while" && frame.open_dos > 0 {
                                frame.open_dos -= 1;
                            } else {
                                frame.conditions.push((frame.brackets, kw));
                            }
                        }
                    }
                    frame.brackets += 1;
                    return;
                }
                if token == ")" || token == "]" {
                    frame.brackets -= 1;
                    frame.after_condition = None;
                    if frame
                        .conditions
                        .last()
                        .is_some_and(|&(d, _)| d == frame.brackets)
                    {
                        frame.after_condition = frame.conditions.pop().map(|(_, kw)| kw);
                    }
                    return;
                }
                if token == "do" {
                    let scala3_do = frame.last_token.as_deref() == Some(")")
                        && matches!(frame.after_condition, Some("while") | Some("for"));
                    if !scala3_do {
                        frame.open_dos += 1;
                    }
                    return;
                }
                if token == "}" {
                    context.current_function.token_count -= 1;
                    context.end_of_function();
                    frame.state = State::Global;
                    context.current_function.token_count += 1;
                    context.current_function.end_line = context.current_line;
                    continue;
                }
                if token == ";" && frame.brackets <= 0 && frame.open_dos == 0 {
                    context.end_of_function();
                    frame.state = State::Global;
                    return;
                }
                if token == "def"
                    && !frame
                        .last_token
                        .as_deref()
                        .is_some_and(|l| l.starts_with('"') || l.starts_with('`'))
                {
                    context.end_of_function();
                    frame.state = State::Global;
                    continue;
                }
                return;
            }
        }
    }
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut stack = vec![Frame::new(FrameCallback::None)];
    // line_start: 0 = inside line, 1 = at line start, 2 = after blank line, 3 = after leading comment
    let mut line_start: u8 = 0;
    let mut after_def = false;

    for mut token in tokens {
        if token.is_newline() {
            line_start = match line_start {
                0 => 1,
                1 => 2,
                2 => 2,
                _ => 1,
            };
            let _ = context.process_token_ref(&token);
            continue;
        }
        if token.is_whitespace() {
            let _ = context.process_token_ref(&token);
            continue;
        }
        if token.is_comment() {
            if line_start == 1 {
                line_start = 3;
            } else if line_start == 0 && token.text.starts_with("/*") && token.text.contains('\n') {
                line_start = 3;
            }
            let _ = context.process_token_ref(&token);
            continue;
        }

        if after_def {
            if context.conditions.contains(&token.text) || is_scala_keyword_for_member(&token.text)
            {
                token.member_name = true;
            }
            after_def = false;
        }
        if token.text == "def" {
            after_def = true;
        } else if token.text == "?" {
            token.member_name = true;
        }

        if line_start != 0 {
            end_body_before_line(&mut stack, &token.text, line_start == 2, context);
            line_start = 0;
        }

        let Some(processed) = context.process_token_ref(&token) else {
            continue;
        };
        let text = processed.text.as_str();
        step(&mut stack, text, context);
        if let Some(frame) = stack.last_mut() {
            frame.last_token = Some(text.to_owned());
        }
    }

    if let Some(frame) = stack.last() {
        if matches!(frame.state, State::ExpectFuncBody | State::FuncBody) {
            context.end_of_function();
        }
    }
    Ok(())
}
