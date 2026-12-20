#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    Code,
    Regex,
    Comment,
    Whitespace,
    Newline,
    Preprocessor,
    JsxMarkup,
    JsxChildBrace,
    JsxChildBraceClose,
    JsxAttributeEnd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoftKeyword {
    None,
    Match,
    Case,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub text: String,
    pub kind: TokenKind,
    pub member_name: bool,
    pub soft_keyword: SoftKeyword,
    pub optional: bool,
    pub ignored_condition: bool,
    pub in_string: bool,
    pub space_before: bool,
    pub interpolation_tokens: Vec<Token>,
    pub interpolation_delimiter: bool,
}

impl Token {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            kind: TokenKind::Code,
            member_name: false,
            soft_keyword: SoftKeyword::None,
            optional: false,
            ignored_condition: false,
            in_string: false,
            space_before: false,
            interpolation_tokens: Vec::new(),
            interpolation_delimiter: false,
        }
    }

    pub(crate) fn with_kind(text: impl Into<String>, kind: TokenKind) -> Self {
        Self {
            text: text.into(),
            kind,
            member_name: false,
            soft_keyword: SoftKeyword::None,
            optional: false,
            ignored_condition: false,
            in_string: false,
            space_before: false,
            interpolation_tokens: Vec::new(),
            interpolation_delimiter: false,
        }
    }

    pub fn member(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            kind: TokenKind::Code,
            member_name: true,
            soft_keyword: SoftKeyword::None,
            optional: false,
            ignored_condition: false,
            in_string: false,
            space_before: false,
            interpolation_tokens: Vec::new(),
            interpolation_delimiter: false,
        }
    }

    pub fn with_optional(mut self) -> Self {
        self.optional = true;
        self
    }

    pub fn with_ignored_condition(mut self) -> Self {
        self.ignored_condition = true;
        self
    }

    pub fn with_in_string(mut self) -> Self {
        self.in_string = true;
        self
    }

    pub fn with_interpolation_delimiter(mut self) -> Self {
        self.interpolation_delimiter = true;
        self
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn is_whitespace(&self) -> bool {
        self.kind == TokenKind::Whitespace
    }

    pub fn is_newline(&self) -> bool {
        self.kind == TokenKind::Newline
    }

    pub fn is_comment(&self) -> bool {
        self.kind == TokenKind::Comment
    }

    pub fn is_code(&self) -> bool {
        matches!(
            self.kind,
            TokenKind::Code
                | TokenKind::Regex
                | TokenKind::Preprocessor
                | TokenKind::JsxMarkup
                | TokenKind::JsxChildBrace
                | TokenKind::JsxChildBraceClose
                | TokenKind::JsxAttributeEnd
        )
    }

    pub fn newline() -> Self {
        Self::with_kind("\n", TokenKind::Newline)
    }

    pub fn jsx_markup(text: impl Into<String>) -> Self {
        Self::with_kind(text, TokenKind::JsxMarkup)
    }

    pub fn jsx_child_brace() -> Self {
        Self::with_kind("{", TokenKind::JsxChildBrace)
    }

    pub fn jsx_child_brace_close() -> Self {
        Self::with_kind("}", TokenKind::JsxChildBraceClose)
    }

    pub fn jsx_attribute_end() -> Self {
        Self::with_kind(";", TokenKind::JsxAttributeEnd)
    }

    pub fn newline_count(&self) -> i64 {
        self.text.chars().filter(|character| *character == '\n').count() as i64
    }
}

#[derive(Clone, Copy, Debug)]
pub struct TokenizeOptions {
    pub c_comments: bool,
    pub hash_comments: bool,
    pub nested_comments: bool,
    pub macros: bool,
    pub triple_quotes: bool,
    pub backtick_strings: bool,
    pub regex_literals: bool,
    pub plain_templates: bool,
    pub jsx_regex: bool,
    pub collapse_shift_operators: bool,
    pub javascript_numbers: bool,
    pub c_family: bool,
    pub cpp_raw_strings: bool,
    pub wildcard_type_arguments: bool,
    pub ruby_regex: bool,
    pub plsql: bool,
}

impl Default for TokenizeOptions {
    fn default() -> Self {
        Self {
            c_comments: true,
            hash_comments: false,
            nested_comments: false,
            macros: true,
            triple_quotes: false,
            backtick_strings: false,
            regex_literals: false,
            plain_templates: false,
            jsx_regex: false,
            collapse_shift_operators: false,
            javascript_numbers: false,
            c_family: false,
            cpp_raw_strings: false,
            wildcard_type_arguments: false,
            ruby_regex: false,
            plsql: false,
        }
    }
}

pub fn tokenize(source: &str) -> Vec<Token> {
    tokenize_with_options(source, TokenizeOptions::default())
}

pub fn tokenize_c_like(source: &str) -> Vec<Token> {
    tokenize_with_options(
        source,
        TokenizeOptions {
            cpp_raw_strings: true,
            wildcard_type_arguments: true,
            ..TokenizeOptions::default()
        },
    )
}

pub fn tokenize_c_family(source: &str) -> Vec<Token> {
    tokenize_with_options(
        source,
        TokenizeOptions {
            c_family: true,
            cpp_raw_strings: true,
            wildcard_type_arguments: true,
            ..TokenizeOptions::default()
        },
    )
}

pub fn match_wildcard_type_arguments(rest: &str) -> Option<usize> {
    if !rest.starts_with('<') {
        return None;
    }
    let (end, has_own_q) = parse_type_arguments(rest, 0, 3)?;
    has_own_q.then_some(end)
}

pub fn is_grouped_type_argument_token(text: &str) -> bool {
    text.starts_with('<')
        && text.ends_with('>')
        && match_wildcard_type_arguments(text) == Some(text.len())
}

fn skip_type_ws(s: &str, mut pos: usize) -> usize {
    while let Some(ch) = s[pos..].chars().next() {
        if ch.is_whitespace() {
            pos += ch.len_utf8();
        } else {
            break;
        }
    }
    pos
}

fn is_type_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '.'
}

fn skip_type_annotations(s: &str, mut pos: usize) -> usize {
    loop {
        if !s[pos..].starts_with('@') {
            break;
        }
        let mut end = pos + 1;
        while let Some(ch) = s[end..].chars().next() {
            if is_type_word_char(ch) {
                end += ch.len_utf8();
            } else {
                break;
            }
        }
        if end == pos + 1 {
            break;
        }
        pos = skip_type_ws(s, end);
    }
    pos
}

fn parse_type(s: &str, mut pos: usize, nesting: usize) -> Option<(usize, bool)> {
    pos = skip_type_annotations(s, pos);
    // Optional variance modifier `(in|out)\s+`
    for kw in ["in", "out"] {
        if let Some(after_kw) = s[pos..].strip_prefix(kw) {
            if let Some(first_ws) = after_kw.chars().next() {
                if first_ws.is_whitespace() {
                    let next_pos = skip_type_ws(s, pos + kw.len());
                    if s[next_pos..].chars().next().is_some_and(is_type_word_char) {
                        pos = next_pos;
                        break;
                    }
                }
            }
        }
    }
    let word_start = pos;
    while let Some(ch) = s[pos..].chars().next() {
        if is_type_word_char(ch) {
            pos += ch.len_utf8();
        } else {
            break;
        }
    }
    if pos == word_start {
        return None;
    }
    if nesting > 0 {
        let after_ws = skip_type_ws(s, pos);
        if s[after_ws..].starts_with('<') {
            if let Some((arg_end, _)) = parse_type_arguments(s, after_ws, nesting) {
                pos = arg_end;
            }
        }
    }
    loop {
        let after_ws = skip_type_ws(s, pos);
        if s[after_ws..].starts_with('[') {
            let inside = skip_type_ws(s, after_ws + 1);
            if s[inside..].starts_with(']') {
                pos = inside + 1;
                continue;
            }
        }
        break;
    }
    let nullable = if s[pos..].starts_with('?') {
        pos += 1;
        true
    } else {
        false
    };
    Some((pos, nullable))
}

fn parse_type_arguments(s: &str, mut pos: usize, nesting: usize) -> Option<(usize, bool)> {
    if !s[pos..].starts_with('<') {
        return None;
    }
    pos += 1;
    let mut has_own_q = false;
    loop {
        pos = skip_type_ws(s, pos);
        let ann_end = skip_type_annotations(s, pos);
        if s[ann_end..].starts_with('?') {
            pos = ann_end + 1;
            has_own_q = true;
        } else {
            let (end, nullable) = parse_type(s, pos, nesting.saturating_sub(1))?;
            pos = end;
            if nullable {
                has_own_q = true;
            }
        }
        // Optional `\s+(extends|super)\s+type`
        let before_bound = pos;
        let ws_end = skip_type_ws(s, pos);
        if ws_end > before_bound {
            for kw in ["extends", "super"] {
                if let Some(after_kw) = s[ws_end..].strip_prefix(kw) {
                    if let Some(first_ws) = after_kw.chars().next() {
                        if first_ws.is_whitespace() {
                            let bound_start = skip_type_ws(s, ws_end + kw.len());
                            let (bound_end, bound_nullable) =
                                parse_type(s, bound_start, nesting.saturating_sub(1))?;
                            pos = bound_end;
                            if bound_nullable {
                                has_own_q = true;
                            }
                            break;
                        }
                    }
                }
            }
        }
        pos = skip_type_ws(s, pos);
        if s[pos..].starts_with(',') {
            pos += 1;
            continue;
        }
        if s[pos..].starts_with('>') {
            return Some((pos + 1, has_own_q));
        }
        return None;
    }
}

pub fn tokenize_perl(source: &str) -> Vec<Token> {
    let tokens = tokenize_with_options(
        source,
        TokenizeOptions {
            c_comments: false,
            hash_comments: true,
            macros: false,
            ..TokenizeOptions::default()
        },
    );
    let mut result = Vec::with_capacity(tokens.len());
    for token in tokens {
        if token.is_code() && token.text.starts_with('$') && token.text.len() > 1 {
            let mut sigil = Token::new("$");
            sigil.space_before = token.space_before;
            let mut name = Token::new(&token.text[1..]);
            name.space_before = false;
            result.push(sigil);
            result.push(name);
        } else {
            result.push(token);
        }
    }
    let mut previous = None;
    for token in &mut result {
        if !token.is_code() {
            continue;
        }
        if previous.as_deref().is_some_and(|previous| matches!(previous, "->" | "::"))
            && perl_member_name(&token.text)
        {
            token.member_name = true;
        }
        previous = Some(token.text.clone());
    }
    result
}

fn perl_member_name(text: &str) -> bool {
    matches!(
        text,
        "if" | "elsif" | "unless" | "while" | "until" | "for" | "foreach" | "when"
            | "given" | "default" | "do" | "&&" | "||" | "and" | "or" | "?" | ":"
            | "else" | "catch" | "switch" | "case"
    )
}

pub fn tokenize_scala(source: &str) -> Vec<Token> {
    let tokens = tokenize_with_options(
        source,
        TokenizeOptions {
            macros: false,
            triple_quotes: true,
            backtick_strings: true,
            ..TokenizeOptions::default()
        },
    );
    finish_scala_tokens(tokens)
}

fn finish_scala_tokens(tokens: Vec<Token>) -> Vec<Token> {
    let mut result = Vec::with_capacity(tokens.len());
    let mut index = 0;
    while index < tokens.len() {
        if tokens[index].text == "??" || tokens[index].text == "??=" {
            let assignment = tokens[index].text == "??=";
            let mut first = Token::new("?");
            first.space_before = tokens[index].space_before;
            first.member_name = true;
            let mut second = Token::new("?");
            second.member_name = true;
            result.push(first);
            result.push(second);
            if assignment {
                result.push(Token::new("="));
            }
            index += 1;
            continue;
        }
        if let Some(end) = scala_signature_end(&tokens, index) {
            let mut text = String::new();
            for token in &tokens[index..=end] {
                text.push_str(&token.text);
            }
            let mut merged = Token::new(text);
            merged.space_before = tokens[index].space_before;
            result.push(merged);
            index = end + 1;
        } else {
            let mut token = tokens[index].clone();
            if token.text == "?" {
                token.member_name = true;
            }
            result.push(token);
            index += 1;
        }
    }
    mark_scala_member_names(&mut result);
    result
}

fn mark_scala_member_names(tokens: &mut [Token]) {
    let mut after_def = false;
    for token in tokens {
        if !token.is_code() {
            continue;
        }
        if token.text == "def" {
            after_def = true;
            continue;
        }
        if after_def {
            if token.text == "?" || scala_member_name(&token.text) {
                token.member_name = true;
            }
            after_def = false;
        }
    }
}

fn scala_member_name(text: &str) -> bool {
    matches!(text, "&&" | "||" | "?" | "if" | "for" | "while" | "catch" | "do" | "case")
        || (!text.is_empty()
            && text.chars().all(|character| {
                "!#%&*+-/:<=>?@\\^|~".contains(character)
            }))
}

fn scala_signature_end(tokens: &[Token], start: usize) -> Option<usize> {
    if !tokens[start].is_code() {
        return None;
    }
    let sequences: &[&[&str]] = &[
        &["=", ":", "="],
        &["<", ":", "<"],
        &["=", ">", ">"],
        &["?", "=", ">"],
    ];
    for sequence in sequences {
        let end = start + sequence.len() - 1;
        if end < tokens.len()
            && sequence.iter().enumerate().all(|(offset, text)| {
                tokens[start + offset].text == *text && !tokens[start + offset].space_before
            })
        {
            return Some(end);
        }
    }
    let first = tokens[start].text.as_str();
    let identifier_operator = first.ends_with('_')
        && first.chars().next().is_some_and(|character| character.is_alphabetic());
    if first != "#" && !identifier_operator {
        return None;
    }
    let mut end = start;
    let mut operators = 0;
    for cursor in start + 1..tokens.len() {
        if tokens[cursor].space_before || !tokens[cursor].is_code() {
            break;
        }
        let text = tokens[cursor].text.as_str();
        if text.is_empty()
            || !text.chars().all(|character| {
                "!#%&*+-/:<=>?@\\^|~".contains(character)
            })
        {
            break;
        }
        end = cursor;
        operators += 1;
    }
    (operators > 0).then_some(end)
}

fn c_family_digraph_end(source: &str) -> Option<usize> {
    if source.starts_with('<') {
        let colon = c_line_splices_end(source, 1);
        if !source[colon..].starts_with(':') {
            return None;
        }
        let end = colon + 1;
        let second_colon = c_line_splices_end(source, end);
        if source[second_colon..].starts_with(':') {
            let after_second = c_line_splices_end(source, second_colon + 1);
            if !matches!(source[after_second..].chars().next(), Some(':' | '>')) {
                return None;
            }
        }
        return Some(end);
    }
    if source.starts_with(':') {
        let end = c_line_splices_end(source, 1);
        let character = source[end..].chars().next()?;
        if matches!(character, ':' | '>') {
            return Some(end + character.len_utf8());
        }
    }
    None
}

fn c_line_splices_end(source: &str, mut position: usize) -> usize {
    while position < source.len() {
        let start = position;
        let rest = &source[position..];
        if rest.starts_with('\\') {
            position += 1;
        } else if rest.starts_with("??/") {
            position += 3;
        } else {
            break;
        }
        while let Some(character) = source[position..].chars().next() {
            if matches!(character, '\r' | '\n') || !character.is_whitespace() {
                break;
            }
            position += character.len_utf8();
        }
        if source[position..].starts_with("\r\n") {
            position += 2;
        } else if source[position..].starts_with('\n') {
            position += 1;
        } else {
            position = start;
            break;
        }
    }
    position
}

pub fn tokenize_javascript(source: &str) -> Vec<Token> {
    let options = TokenizeOptions {
        regex_literals: true,
        plain_templates: !source.contains("${"),
        javascript_numbers: true,
        macros: false,
        wildcard_type_arguments: true,
        ..TokenizeOptions::default()
    };
    let tokens = if source.contains('`') && source.contains("${") {
        crate::template::tokenize_javascript(source, options)
    } else {
        tokenize_with_options(source, options)
    };
    finish_javascript_tokens(tokens)
}

pub fn tokenize_tsx(source: &str) -> Vec<Token> {
    let options = TokenizeOptions {
        regex_literals: true,
        backtick_strings: true,
        jsx_regex: true,
        javascript_numbers: true,
        macros: false,
        wildcard_type_arguments: true,
        ..TokenizeOptions::default()
    };
    let tokens = if source.contains('`') && source.contains("${") {
        crate::template::tokenize_atomic(source, options)
    } else {
        tokenize_with_options(source, options)
    };
    let tokens = crate::tsx::tokenize_jsx(tokens);
    finish_javascript_tokens(pack_tsx_type_arguments(tokens))
}

fn pack_tsx_type_arguments(tokens: Vec<Token>) -> Vec<Token> {
    let mut result = Vec::with_capacity(tokens.len());
    let mut index = 0;
    while index < tokens.len() {
        if tokens[index].text == "<" {
            if let Some((end, text)) = packed_tsx_type_argument(&tokens, index) {
                if tsx_type_argument_allowed(&result) {
                    let mut packed = Token::new(text);
                    packed.space_before = tokens[index].space_before;
                    result.push(packed);
                    index = end + 1;
                    continue;
                }
            }
        }
        result.push(tokens[index].clone());
        index += 1;
    }
    result
}

fn packed_tsx_type_argument(tokens: &[Token], start: usize) -> Option<(usize, String)> {
    let mut cursor = start + 1;
    let mut text = "<".to_owned();
    let mut expect_name = true;
    loop {
        let token = tokens.get(cursor)?;
        if token.space_before || token.is_whitespace() || token.is_comment() {
            return None;
        }
        if token.text == ">" && !expect_name {
            text.push('>');
            return packed_type_argument_text(&text).then_some((cursor, text));
        }
        if expect_name {
            if matches!(token.text.as_str(), "." | ">") {
                return None;
            }
            text.push_str(&token.text);
            expect_name = false;
        } else if token.text == "." {
            text.push('.');
            expect_name = true;
        } else {
            return None;
        }
        cursor += 1;
    }
}

fn tsx_type_argument_allowed(tokens: &[Token]) -> bool {
    let Some(previous) = tokens
        .iter()
        .rev()
        .find(|token| token.is_code() && !token.text.trim().is_empty())
    else {
        return false;
    };
    !matches!(
        previous.text.as_str(),
        "(" | "[" | "{" | "}" | ">" | "," | "=" | "=>" | "return" | "?" | ":"
            | "&&" | "||" | "??" | "!" | "yield" | "default" | "case" | ";"
    )
}

pub(crate) fn is_packed_type_argument(token: &Token) -> bool {
    packed_type_argument_text(&token.text)
}

fn packed_type_argument_text(text: &str) -> bool {
    let Some(inner) = text
        .strip_prefix('<')
        .and_then(|text| text.strip_suffix('>'))
    else {
        return false;
    };
    !inner.is_empty()
        && inner.split('.').all(|segment| {
            let mut characters = segment.chars();
            characters
                .next()
                .is_some_and(|character| character.is_ascii_alphabetic())
                && characters.all(|character| character.is_ascii_alphanumeric())
        })
}

fn finish_javascript_tokens(tokens: Vec<Token>) -> Vec<Token> {
    let mut tokens = combine_javascript_optional_names(split_nullish_assignments(tokens));
    mark_spaced_javascript_optional_tokens(&mut tokens);
    tokens
}

fn javascript_number_end(source: &str) -> usize {
    let bytes = source.as_bytes();
    for (prefix, radix) in [("0x", 16), ("0X", 16), ("0b", 2), ("0B", 2), ("0o", 8), ("0O", 8)] {
        if source.starts_with(prefix) {
            let mut index = prefix.len();
            while index < bytes.len() {
                let character = bytes[index] as char;
                let valid = match radix {
                    16 => character.is_ascii_hexdigit() || character == '_',
                    8 => matches!(character, '0'..='7' | '_'),
                    _ => matches!(character, '0' | '1' | '_'),
                };
                if !valid {
                    break;
                }
                index += 1;
            }
            if index > prefix.len() {
                if bytes.get(index) == Some(&b'n') {
                    index += 1;
                }
                return index;
            }
        }
    }

    let mut index = 0_usize;
    while index < bytes.len() && (bytes[index].is_ascii_digit() || bytes[index] == b'_') {
        index += 1;
    }
    if index < bytes.len() && matches!(bytes[index], b'e' | b'E') {
        let exponent = index;
        index += 1;
        if index < bytes.len() && matches!(bytes[index], b'+' | b'-') {
            index += 1;
        }
        let digits = index;
        while index < bytes.len() && (bytes[index].is_ascii_digit() || bytes[index] == b'_') {
            index += 1;
        }
        if index == digits {
            index = exponent;
        }
    }
    if bytes.get(index) == Some(&b'n') {
        index += 1;
    }
    index
}

fn split_nullish_assignments(tokens: Vec<Token>) -> Vec<Token> {
    let mut result = Vec::with_capacity(tokens.len());
    for token in tokens {
        if token.text == "??=" {
            let mut coalesce = token;
            coalesce.text = "??".to_owned();
            let assign = Token::new("=");
            result.push(coalesce);
            result.push(assign);
        } else {
            result.push(token);
        }
    }
    result
}

pub fn tokenize_script(source: &str) -> Vec<Token> {
    tokenize_with_options(
        source,
        TokenizeOptions {
            c_comments: false,
            hash_comments: true,
            nested_comments: false,
            macros: false,
            triple_quotes: true,
            backtick_strings: true,
            regex_literals: false,
            plain_templates: false,
            jsx_regex: false,
            collapse_shift_operators: false,
            javascript_numbers: false,
            c_family: false,
            cpp_raw_strings: false,
            wildcard_type_arguments: false,
            ruby_regex: false,
            plsql: false,
        },
    )
}

pub fn tokenize_ruby(source: &str) -> Vec<Token> {
    tokenize_ruby_impl(source, false)
}

fn tokenize_ruby_impl(source: &str, fragment: bool) -> Vec<Token> {
    let options = TokenizeOptions {
        c_comments: false,
        hash_comments: true,
        macros: false,
        backtick_strings: false,
        regex_literals: true,
        ruby_regex: true,
        ..TokenizeOptions::default()
    };
    let tokens = if source.contains("#{") {
        tokenize_ruby_interpolated_stream(source, options, fragment)
    } else {
        let mut out = Vec::new();
        tokenize_with_options_impl(source, options, fragment, &mut out);
        out
    };
    let mut tokens = normalize_ruby_tokens(tokens);
    mark_ruby_member_names(&mut tokens);
    tokens
}

fn tokenize_ruby_interpolated_stream(
    source: &str,
    options: TokenizeOptions,
    fragment: bool,
) -> Vec<Token> {
    let mut result = Vec::new();
    let mut bracket_stack: Vec<bool> = Vec::new();
    let mut current = source.to_owned();
    let mut is_fragment = fragment;
    loop {
        let mut tokens = Vec::new();
        tokenize_with_options_impl(&current, options, is_fragment, &mut tokens);
        let mut cursor = 0_usize;
        let mut restarted = false;
        for token in tokens {
            let start = current[cursor..]
                .find(token.text.as_str())
                .map(|rel| cursor + rel)
                .unwrap_or(cursor);
            cursor = start + token.text.len();
            if token.kind == TokenKind::Code && token.text == "{" {
                bracket_stack.push(false);
                result.push(token);
            } else if token.kind == TokenKind::Code && token.text == "}" {
                if let Some(is_interp) = bracket_stack.pop() {
                    result.push(token);
                    if is_interp {
                        current = format!("\"{}", &current[start + 1..]);
                        is_fragment = true;
                        restarted = true;
                        break;
                    }
                } else {
                    result.push(token);
                }
            } else if token.kind == TokenKind::Code && token.text.starts_with('"') {
                if let Some(marker) = ruby_interpolation_marker(token.text.as_str(), 0) {
                    let mut prefix = token.text[..marker].to_owned();
                    prefix.push('"');
                    let mut prefix_token = Token::new(prefix);
                    prefix_token.space_before = token.space_before;
                    result.push(prefix_token);
                    result.push(Token::new("${"));
                    bracket_stack.push(true);
                    current = current[start + marker + 2..].to_owned();
                    is_fragment = true;
                    restarted = true;
                    break;
                }
                result.push(token);
            } else {
                result.push(token);
            }
        }
        if !restarted {
            break;
        }
    }
    result
}

fn mark_ruby_member_names(tokens: &mut [Token]) {
    let mut name_follows = false;
    for token in tokens {
        if token.is_whitespace() && !token.is_newline() {
            continue;
        }
        if token.is_newline() {
            name_follows = false;
            continue;
        }
        if name_follows && is_ruby_keyword(&token.text) {
            token.member_name = true;
        }
        name_follows = matches!(token.text.as_str(), "." | "def");
    }
}

fn is_ruby_keyword(text: &str) -> bool {
    matches!(
        text,
        "begin" | "end" | "do" | "then" | "def" | "class" | "module" | "it"
            | "not" | "in" | "if" | "unless" | "else" | "elsif" | "elseif"
            | "elif" | "case" | "when" | "while" | "until" | "for" | "foreach"
            | "and" | "or" | "rescue" | "ensure" | "try" | "catch" | "finally"
            | "except" | "switch" | "with" | "return" | "yield"
    )
}

fn split_ruby_interpolations(tokens: Vec<Token>) -> Vec<Token> {
    let mut result = Vec::with_capacity(tokens.len());
    for token in tokens {
        if token.kind == TokenKind::Code && token.text.starts_with('"') {
            if let Some(split) = split_ruby_string(&token) {
                result.extend(split);
                continue;
            }
        }
        result.push(token);
    }
    result
}

fn split_ruby_string(token: &Token) -> Option<Vec<Token>> {
    let text = token.text.as_str();
    let marker = ruby_interpolation_marker(text, 0)?;
    let mut result = Vec::new();
    let mut segment_start = 0;
    let mut synthetic_quote = false;
    let mut position = marker;
    loop {
        let mut prefix = if synthetic_quote {
            format!("\"{}", &text[segment_start..position])
        } else {
            text[segment_start..position].to_owned()
        };
        prefix.push('"');
        let mut string_token = Token::new(prefix);
        string_token.space_before = token.space_before && segment_start == 0;
        result.push(string_token);
        result.push(Token::new("${"));
        let expression_start = position + 2;
        let expression_end = ruby_interpolation_end(text, expression_start)?;
        result.extend(tokenize_ruby_impl(&text[expression_start..expression_end], true));
        result.push(Token::new("}"));
        segment_start = expression_end + 1;
        synthetic_quote = true;
        let Some(next) = ruby_interpolation_marker(text, segment_start) else {
            let suffix = if synthetic_quote {
                format!("\"{}", &text[segment_start..])
            } else {
                text[segment_start..].to_owned()
            };
            let mut suffix_token = Token::new(suffix);
            suffix_token.space_before = false;
            result.push(suffix_token);
            return Some(result);
        };
        position = next;
    }
}

fn ruby_interpolation_marker(source: &str, start: usize) -> Option<usize> {
    let mut backslashes = 0_usize;
    for (relative, character) in source[start..].char_indices() {
        let index = start + relative;
        if character == '#' && source[index + 1..].starts_with('{') && backslashes % 2 == 0 {
            return Some(index);
        }
        if character == '\\' {
            backslashes += 1;
        } else {
            backslashes = 0;
        }
    }
    None
}

fn ruby_interpolation_end(source: &str, start: usize) -> Option<usize> {
    let mut depth = 1_usize;
    let mut position = start;
    let mut quote = None;
    while position < source.len() {
        let rest = &source[position..];
        let character = rest.chars().next().expect("nonempty remainder");
        if character == '\\' {
            position += character.len_utf8();
            if let Some(next) = source[position..].chars().next() {
                position += next.len_utf8();
            }
            continue;
        }
        if let Some(delimiter) = quote {
            if character == delimiter {
                quote = None;
            }
            position += character.len_utf8();
            continue;
        }
        match character {
            '"' | '\'' => quote = Some(character),
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(position);
                }
            }
            _ => {}
        }
        position += character.len_utf8();
    }
    None
}

fn normalize_ruby_tokens(tokens: Vec<Token>) -> Vec<Token> {
    let tokens = split_ruby_operators(tokens);
    let mut result = Vec::with_capacity(tokens.len());
    let mut index = 0;
    while index < tokens.len() {
        let mut token = tokens[index].clone();

        if token.text == "@" {
            let mut cursor = index + 1;
            while cursor < tokens.len() && tokens[cursor].text == "@" {
                cursor += 1;
            }
            if cursor < tokens.len()
                && tokens[cursor].is_code()
                && is_ruby_name_start(&tokens[cursor].text)
            {
                for part in &tokens[index + 1..=cursor] {
                    token.text.push_str(&part.text);
                }
                index = cursor;
            }
        }
        absorb_ruby_suffixes(&tokens, &mut index, &mut token);

        if ruby_label_base(&token)
            && index + 1 < tokens.len()
            && tokens[index + 1].is_code()
            && tokens[index + 1].text == ":"
        {
            token.text.push(':');
            index += 1;
            result.push(token);
            index += 1;
            continue;
        }

        if token.text == ":" && index + 1 < tokens.len() && tokens[index + 1].is_code() {
            let next = &tokens[index + 1];
            if next.text.starts_with('@') || is_ruby_name_start(&next.text) {
                let mut cursor = index + 1;
                let mut symbol = token.text.clone();
                while cursor < tokens.len() && tokens[cursor].text == "@" {
                    symbol.push('@');
                    cursor += 1;
                }
                if cursor < tokens.len()
                    && tokens[cursor].is_code()
                    && is_ruby_name_start(&tokens[cursor].text)
                {
                    symbol.push_str(&tokens[cursor].text);
                    token.text = symbol;
                    index = cursor;
                    absorb_ruby_suffixes(&tokens, &mut index, &mut token);
                    result.push(token);
                    index += 1;
                    continue;
                }
            } else if matches!(next.text.as_str(), "*" | "**")
                && ruby_operator_colon_allowed(&tokens, index)
            {
                token.text.push_str(&next.text);
                index += 1;
                result.push(token);
                index += 1;
                continue;
            }
        }
        result.push(token);
        index += 1;
    }
    result
}

fn split_ruby_operators(tokens: Vec<Token>) -> Vec<Token> {
    let mut result = Vec::with_capacity(tokens.len());
    for (index, token) in tokens.iter().enumerate() {
        if token.text == "::"
            && index > 0
            && ruby_label_base(&tokens[index - 1])
        {
            let mut first = Token::new(":");
            first.space_before = token.space_before;
            result.push(first);
            result.push(Token::new(":"));
        } else if token.text == "?."
            && index > 0
            && ruby_label_base(&tokens[index - 1])
        {
            let mut question = Token::new("?");
            question.space_before = token.space_before;
            result.push(question);
            result.push(Token::new("."));
        } else if token.text == "!="
            && index > 0
            && ruby_label_base(&tokens[index - 1])
        {
            let mut bang = Token::new("!");
            bang.space_before = token.space_before;
            result.push(bang);
            result.push(Token::new("="));
        } else {
            result.push(token.clone());
        }
    }
    result
}

fn absorb_ruby_suffixes(tokens: &[Token], index: &mut usize, token: &mut Token) {
    while *index + 1 < tokens.len()
        && tokens[*index + 1].is_code()
        && ruby_suffix_allowed(token)
    {
        let suffix = &tokens[*index + 1].text;
        let allowed = (suffix == "?"
            && !token.text.ends_with('?')
            && !token.text.ends_with('!'))
            || (suffix == "!" && !token.text.ends_with('!'));
        if !allowed {
            break;
        }
        token.text.push_str(suffix);
        *index += 1;
    }
}

fn ruby_suffix_allowed(token: &Token) -> bool {
    token.is_code()
        && !token.text.starts_with('$')
        && token.text != ":"
        && token.text != "::"
        && token
            .text
            .chars()
            .next()
            .is_some_and(|character| character.is_alphabetic() || matches!(character, '_' | '@' | ':'))
}

fn ruby_label_base(token: &Token) -> bool {
    token.is_code()
        && token
            .text
            .chars()
            .next()
            .is_some_and(|character| character.is_alphabetic() || character == '_')
        && token
            .text
            .chars()
            .all(|character| character.is_alphanumeric() || character == '_')
}

fn is_ruby_name_start(text: &str) -> bool {
    text.chars()
        .next()
        .is_some_and(|character| character.is_alphabetic() || character == '_')
}

fn ruby_operator_colon_allowed(tokens: &[Token], index: usize) -> bool {
    if index == 0 {
        return true;
    }
    match tokens[index - 1].text.as_str() {
        "?" | "$" => false,
        "\\" if index > 1 && tokens[index - 2].text == "?" => false,
        _ => true,
    }
}

struct RubyHeredocHeader<'a> {
    label: &'a str,
    indent: bool,
    end: usize,
}

fn ruby_append_regex(source: &str) -> bool {
    source.match_indices("<<").any(|(index, _)| {
        let mut horizontal = 0;
        for character in source[index + 2..].chars() {
            if matches!(character, '\r' | '\n') || !character.is_whitespace() {
                break;
            }
            horizontal += character.len_utf8();
        }
        source[index + 2 + horizontal..].starts_with('/')
    })
}

fn ruby_heredoc_header(source: &str, start: usize) -> Option<RubyHeredocHeader<'_>> {
    if !source[start..].starts_with("<<") {
        return None;
    }
    let mut position = start + 2;
    let indent = matches!(source[position..].chars().next(), Some('-' | '~'));
    if indent {
        position += 1;
    }
    let quote = source[position..]
        .chars()
        .next()
        .filter(|character| matches!(character, '\'' | '"' | '`'));
    if let Some(quote) = quote {
        position += quote.len_utf8();
    }
    let label_start = position;
    let first = source[position..].chars().next()?;
    if !first.is_ascii_alphabetic() && first != '_' {
        return None;
    }
    position += first.len_utf8();
    while let Some(character) = source[position..].chars().next() {
        if !character.is_ascii_alphanumeric() && character != '_' {
            break;
        }
        position += character.len_utf8();
    }
    if let Some(quote) = quote {
        if !source[position..].starts_with(quote) {
            return None;
        }
        position += quote.len_utf8();
    }
    Some(RubyHeredocHeader {
        label: &source[label_start..position - quote.map_or(0, char::len_utf8)],
        indent,
        end: position,
    })
}

fn ruby_heredoc_range(
    source: &str,
    header: &RubyHeredocHeader<'_>,
    previous_end: usize,
) -> Option<(usize, usize)> {
    let newline = source[header.end..].find('\n')? + header.end;
    let body_start = newline + 1;
    let search_start = body_start.max(previous_end);
    let mut line_start = search_start;
    if line_start > 0 && !source[..line_start].ends_with('\n') {
        line_start = source[line_start..]
            .find('\n')
            .map(|relative| line_start + relative + 1)
            .unwrap_or(source.len());
    }
    while line_start < source.len() {
        let line_end = source[line_start..]
            .find('\n')
            .map(|relative| line_start + relative)
            .unwrap_or(source.len());
        let line = source[line_start..line_end].strip_suffix('\r').unwrap_or(
            &source[line_start..line_end],
        );
        let matches = if header.indent {
            line.trim_start_matches([' ', '\t']) == header.label
        } else {
            line == header.label
        };
        if matches {
            return Some((body_start, line_end));
        }
        if line_end == source.len() {
            break;
        }
        line_start = line_end + 1;
    }
    None
}

fn ruby_append_literal_end(source: &str, start: usize) -> Option<usize> {
    if !source[start..].starts_with("<<") {
        return None;
    }
    let mut position = start + 2;
    for character in source[position..].chars() {
        if matches!(character, '\r' | '\n') || !character.is_whitespace() {
            break;
        }
        position += character.len_utf8();
    }
    if !source[position..].starts_with('/') {
        return None;
    }
    let end = regex_end(&source[position..])?;
    let literal = &source[position..position + end];
    if literal.contains("#{") && literal.matches('{').count() != literal.matches('}').count() {
        return None;
    }
    Some(position + end)
}

fn ruby_documentation_end(source: &str, start: usize, allow_initial: bool) -> Option<usize> {
    if start == 0 && !allow_initial {
        return None;
    }
    if start > 0 && !source[..start].ends_with('\n') {
        return None;
    }
    let rest = &source[start..];
    if rest.starts_with("__END__") {
        let after = &rest[7..];
        if after.is_empty() || after.starts_with(['\r', '\n']) {
            return Some(source.len());
        }
    }
    if !rest.starts_with("=begin") {
        return None;
    }
    let after = &rest[6..];
    if !after.is_empty() && !after.chars().next().is_some_and(char::is_whitespace) {
        return None;
    }
    let Some(first_newline) = rest.find('\n') else {
        return Some(source.len());
    };
    let mut line_start = start + first_newline + 1;
    while line_start < source.len() {
        let line_end = source[line_start..]
            .find('\n')
            .map(|relative| line_start + relative)
            .unwrap_or(source.len());
        let line = &source[line_start..line_end];
        if let Some(after_end) = line.strip_prefix("=end") {
            if after_end.is_empty()
                || after_end.chars().next().is_some_and(char::is_whitespace)
            {
                return Some(line_end);
            }
        }
        if line_end == source.len() {
            break;
        }
        line_start = line_end + 1;
    }
    Some(source.len())
}

fn ruby_percent_literal_end(source: &str, start: usize) -> Option<usize> {
    if !source[start..].starts_with('%') {
        return None;
    }
    if let Some(previous) = source[..start].chars().next_back() {
        if previous.is_alphanumeric() || matches!(previous, '_' | ')' | ']' | '}') {
            return None;
        }
    }
    let mut position = start + 1;
    let first = source[position..].chars().next()?;
    let (regex, typed, delimiter) = if matches!(first, 'q' | 'Q' | 'w' | 'W' | 'i' | 'I' | 's' | 'x') {
        position += first.len_utf8();
        (false, true, source[position..].chars().next()?)
    } else if first == 'r' {
        position += 1;
        (true, true, source[position..].chars().next()?)
    } else {
        (false, false, first)
    };
    let pair_close = match delimiter {
        '{' => Some('}'),
        '(' => Some(')'),
        '[' => Some(']'),
        '<' => Some('>'),
        _ => None,
    };
    if pair_close.is_none()
        && (delimiter.is_alphanumeric()
            || matches!(delimiter, '_' | ')' | ']' | '}' | '>')
            || delimiter.is_whitespace()
            || (!typed && delimiter == '='))
    {
        return None;
    }
    position += delimiter.len_utf8();
    if let Some(close) = pair_close {
        let mut depth = 1_usize;
        while position < source.len() {
            let character = source[position..].chars().next().expect("nonempty remainder");
            if character == '\\' {
                position += 1;
                if let Some(next) = source[position..].chars().next() {
                    position += next.len_utf8();
                }
                continue;
            }
            if character == delimiter {
                depth += 1;
            } else if character == close {
                depth -= 1;
                if depth == 0 {
                    position += character.len_utf8();
                    if regex {
                        while source[position..]
                            .chars()
                            .next()
                            .is_some_and(|next| next.is_ascii_lowercase())
                        {
                            position += 1;
                        }
                    }
                    return Some(position);
                }
            }
            position += character.len_utf8();
        }
        return None;
    }
    while position < source.len() {
        let character = source[position..].chars().next().expect("nonempty remainder");
        if character == '\\' {
            position += 1;
            if let Some(next) = source[position..].chars().next() {
                position += next.len_utf8();
            }
            continue;
        }
        if character == delimiter {
            position += character.len_utf8();
            if regex {
                while source[position..]
                    .chars()
                    .next()
                    .is_some_and(|next| next.is_ascii_lowercase())
                {
                    position += 1;
                }
            }
            return Some(position);
        }
        if !regex && matches!(character, '\r' | '\n') {
            return None;
        }
        position += character.len_utf8();
    }
    None
}

fn ruby_quoted_end(source: &str, start: usize) -> usize {
    let quote = source[start..].chars().next().expect("quoted start");
    let mut position = start + quote.len_utf8();
    while position < source.len() {
        let character = source[position..].chars().next().expect("nonempty remainder");
        if character == '\\' {
            position += character.len_utf8();
            if let Some(next) = source[position..].chars().next() {
                position += next.len_utf8();
            }
            continue;
        }
        position += character.len_utf8();
        if character == quote {
            break;
        }
    }
    position
}

fn ruby_heredoc_ranges(source: &str, fragment: bool) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut position = 0;
    let mut heredoc_start = 0;
    let mut heredoc_end = 0;
    let mut can_regex = true;
    let mut expect_property = false;
    while position < source.len() {
        let rest = &source[position..];
        let character = rest.chars().next().expect("nonempty remainder");
        let in_heredoc = position >= heredoc_start && position < heredoc_end;
        if let Some(end) = ruby_documentation_end(source, position, !fragment) {
            position = end;
            continue;
        }
        if character.is_whitespace() {
            position += character.len_utf8();
            continue;
        }
        if character == '%' {
            if let Some(end) = ruby_percent_literal_end(source, position) {
                position = end;
                can_regex = false;
                expect_property = false;
                continue;
            }
        }
        if character == '#' {
            position += rest.find(['\r', '\n']).unwrap_or(rest.len());
            continue;
        }
        if !in_heredoc && character == '<' && !expect_property {
            if let Some(header) = ruby_heredoc_header(source, position) {
                if let Some((start, end)) = ruby_heredoc_range(source, &header, heredoc_end) {
                    heredoc_start = start;
                    heredoc_end = end;
                    ranges.push((start, end));
                }
            } else if let Some(end) = ruby_append_literal_end(source, position) {
                position = end;
                can_regex = false;
                expect_property = false;
                continue;
            }
        }
        if character == ':' && rest.starts_with("::") {
            position += 2;
            can_regex = false;
            expect_property = true;
            continue;
        }
        if character == '\\' && expect_property && rest[1..].starts_with(['\r', '\n']) {
            position += 1;
            continue;
        }
        if character == '/' && can_regex {
            if let Some(end) = regex_end(rest) {
                position += end;
                can_regex = false;
                expect_property = false;
                continue;
            }
        }
        if matches!(character, '\'' | '"') {
            position = ruby_quoted_end(source, position);
            can_regex = false;
            expect_property = false;
            continue;
        }
        if character.is_alphabetic() || matches!(character, '_' | '$') {
            let end = rest
                .char_indices()
                .find_map(|(index, next)| {
                    (!(next.is_alphanumeric() || matches!(next, '_' | '$'))).then_some(index)
                })
                .unwrap_or(rest.len());
            let word = &rest[..end];
            if expect_property {
                can_regex = false;
                expect_property = false;
            } else {
                can_regex = matches!(
                    word,
                    "return" | "typeof" | "instanceof" | "in" | "new" | "delete"
                        | "void" | "throw" | "case" | "do" | "else" | "yield" | "if"
                        | "unless" | "elsif" | "when" | "while" | "until" | "and" | "or"
                        | "not" | "then" | "next" | "break"
                );
            }
            position += end;
            continue;
        }
        if character.is_ascii_digit() {
            position += character.len_utf8();
            while let Some(next) = source[position..].chars().next() {
                if !next.is_alphanumeric() && !matches!(next, '.' | '_') {
                    break;
                }
                position += next.len_utf8();
            }
            can_regex = false;
            expect_property = false;
            continue;
        }
        match character {
            '(' | '[' | '{' | '=' | ',' | '?' | ':' | '!' | '&' | '|' | ';' => {
                can_regex = true;
                expect_property = false;
            }
            ')' | ']' | '}' => {
                can_regex = false;
                expect_property = false;
            }
            '.' => {
                can_regex = false;
                expect_property = true;
            }
            '@' => {
                while source[position..].starts_with('@') {
                    position += 1;
                }
                can_regex = false;
                expect_property = true;
                continue;
            }
            '+' | '-' | '*' | '%' | '~' | '^' => {
                can_regex = true;
                expect_property = false;
            }
            _ => {
                can_regex = false;
                expect_property = false;
            }
        }
        position += character.len_utf8();
    }
    ranges
}

pub fn tokenize_rust(source: &str) -> Vec<Token> {
    let mut tokens = tokenize_with_options(
        source,
        TokenizeOptions {
            nested_comments: true,
            macros: false,
            ..TokenizeOptions::default()
        },
    );
    mark_rust_closures(&mut tokens);
    tokens
}

fn mark_rust_closures(tokens: &mut [Token]) {
    let openers = [
        "(", "[", "{", ",", ";", ":", "=", "=>", "->", "&&", "||", "|", "move",
        "async", "return",
    ];
    let mut last: Option<String> = None;
    for token in tokens.iter_mut() {
        if token.is_whitespace() || token.is_newline() {
            continue;
        }
        if token.is_comment() {
            continue;
        }
        let original = token.text.clone();
        if original == "||" && last.as_deref().is_some_and(|last| openers.contains(&last)) {
            token.text = "|".to_owned();
        }
        last = Some(original);
    }
}

pub fn tokenize_with_options(source: &str, options: TokenizeOptions) -> Vec<Token> {
    let mut tokens = Vec::new();
    tokenize_with_options_impl(source, options, false, &mut tokens);
    tokens
}

pub(crate) fn tokenize_with_options_into(
    source: &str,
    options: TokenizeOptions,
    tokens: &mut Vec<Token>,
) {
    tokenize_with_options_impl(source, options, false, tokens);
}

fn tokenize_with_options_impl(
    source: &str,
    options: TokenizeOptions,
    fragment: bool,
    tokens: &mut Vec<Token>,
) {
    let start_len = tokens.len();
    let mut position = 0;
    let regex_jump_scan = options.regex_literals && !options.jsx_regex && has_operator_slash(source);
    let ruby_heredoc_ranges = if options.ruby_regex && ruby_append_regex(source) {
        ruby_heredoc_ranges(source, fragment)
    } else {
        Vec::new()
    };
    while position < source.len() {
        let rest = &source[position..];
        let character = rest.chars().next().expect("nonempty remainder");

        if options.ruby_regex {
            if let Some(end) = ruby_documentation_end(source, position, !fragment) {
                for _ in 0..rest[..end - position].matches('\n').count() {
                    tokens.push(Token::newline());
                }
                position = end;
                continue;
            }
        }

        if character == '\n' || character == '\r' {
            if character == '\r' && !rest.starts_with("\r\n") && options.javascript_numbers {
                tokens.push(Token::with_kind("\r", TokenKind::Whitespace));
                position += 1;
                continue;
            }
            let width = if character == '\r' && rest.starts_with("\r\n") {
                2
            } else {
                character.len_utf8()
            };
            tokens.push(Token::with_kind("\n", TokenKind::Newline));
            position += width;
            continue;
        }

        if options.plsql && rest.starts_with("--") {
            let end = rest.find('\n').unwrap_or(rest.len());
            tokens.push(Token::with_kind(&rest[..end], TokenKind::Comment));
            position += end;
            continue;
        }

        if options.jsx_regex
            && character == '/'
            && position > 0
            && source.as_bytes()[position - 1] == b'<'
            && jsx_closing_tag_end(rest).is_some()
        {
            tokens.push(Token::new("/"));
            position += 1;
            continue;
        }

        if options.c_comments && rest.starts_with("//") {
            if options.jsx_regex {
                let line_end = rest.find('\n').unwrap_or(rest.len());
                if let Some(close) = jsx_closing_tag_offset(&rest[..line_end]) {
                    tokens.push(Token::with_kind(&rest[..close], TokenKind::Comment));
                    position += close;
                    continue;
                }
            }
            let end = if options.c_family {
                let bytes = rest.as_bytes();
                let mut i = 2;
                while i < bytes.len() {
                    if bytes[i] == b'\\' && i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                        i += 2;
                        continue;
                    }
                    if bytes[i] == b'\n' {
                        break;
                    }
                    i += 1;
                }
                i
            } else if options.javascript_numbers {
                rest.find(['\r', '\n', '\u{2028}', '\u{2029}'])
                    .unwrap_or(rest.len())
            } else {
                rest.find('\n').unwrap_or(rest.len())
            };
            tokens.push(Token::with_kind(&rest[..end], TokenKind::Comment));
            position += end;
            continue;
        }

        if options.c_comments && rest.starts_with("/*") {
            let end = block_comment_end(rest, options.nested_comments);
            tokens.push(Token::with_kind(&rest[..end], TokenKind::Comment));
            position += end;
            continue;
        }

        if options.hash_comments && character == '#' {
            let end = rest.find('\n').unwrap_or(rest.len());
            tokens.push(Token::with_kind(&rest[..end], TokenKind::Comment));
            position += end;
            continue;
        }

        if options.javascript_numbers && character == '#' {
            let mut end = position + 1;
            if source[end..]
                .chars()
                .next()
                .is_some_and(is_identifier_start)
            {
                while end < source.len() {
                    let next = source[end..].chars().next().expect("nonempty remainder");
                    if !is_identifier_continue(next) {
                        break;
                    }
                    end += next.len_utf8();
                }
                tokens.push(Token::new(&source[position..end]));
                position = end;
                continue;
            }
        }

        if options.macros && character == '#' {
            let mut end = 0;
            for (index, next) in rest.char_indices() {
                if next == '\n' {
                    let continued = rest[..index].chars().next_back() == Some('\\');
                    if !continued {
                        break;
                    }
                }
                end = index + next.len_utf8();
            }
            if end == 0 {
                end = rest.len();
            }
            tokens.push(Token::with_kind(&rest[..end], TokenKind::Preprocessor));
            position += end;
            continue;
        }

        if options.plsql {
            if let Some(end) = plsql_alternative_quote_end(rest) {
                tokens.push(Token::new(&rest[..end]));
                position += end;
                continue;
            }
        }

        if options.cpp_raw_strings {
            if let Some(end) = cpp_raw_string_end(rest) {
                tokens.push(Token::new(&rest[..end]));
                position += end;
                continue;
            }
        }

        if options.ruby_regex && character == '%' {
            if let Some(end) = ruby_percent_literal_end(source, position) {
                tokens.push(Token::new(&source[position..end]));
                position = end;
                continue;
            }
        }

        if options.plain_templates && character == '`' {
            if let Some(end) = delimited_string_end(rest, '`') {
                if end > 1 {
                    tokens.push(Token::new("`"));
                    tokens.push(Token::new(&rest[..end]));
                    tokens.push(Token::new("`"));
                    position += end;
                    continue;
                }
            }
        }

        if options.regex_literals && character == '/' {
            let in_ruby_heredoc = ruby_heredoc_ranges
                .iter()
                .any(|(start, end)| position >= *start && position < *end);
            let allowed = !in_ruby_heredoc
                && (regex_allowed(&tokens, options.jsx_regex, options.ruby_regex)
                    || (regex_jump_scan && after_jump_statement(&tokens)));
            if allowed {
                if let Some(end) = regex_end(rest) {
                    if options.jsx_regex && jsx_closing_tag_offset(&rest[..end]).is_some() {
                        tokens.push(Token::new("/"));
                        position += 1;
                        continue;
                    }
                    if options.ruby_regex
                        && ruby_unbalanced_interpolation(&rest[..end])
                    {
                        tokens.push(Token::new("/"));
                        position += 1;
                        continue;
                    }
                    tokens.push(Token::with_kind(&rest[..end], TokenKind::Regex));
                    position += end;
                    continue;
                }
            }
        }

        if character.is_whitespace() {
            let end = rest
                .char_indices()
                .find_map(|(index, next)| {
                    (next == '\n' || next == '\r' || !next.is_whitespace()).then_some(index)
                })
                .unwrap_or(rest.len());
            tokens.push(Token::with_kind(&rest[..end], TokenKind::Whitespace));
            position += end;
            continue;
        }

        if let Some(end) = string_end(rest, options) {
            tokens.push(Token::new(&rest[..end]));
            position += end;
            continue;
        }

        if options.cpp_raw_strings
            && character == '.'
            && rest.as_bytes().get(1).is_some_and(u8::is_ascii_digit)
        {
            let bytes = rest.as_bytes();
            let mut end = 1;
            while end < bytes.len() && bytes[end].is_ascii_digit() {
                end += 1;
            }
            if end < bytes.len() && matches!(bytes[end], b'e' | b'E') {
                let e_pos = end;
                end += 1;
                if end < bytes.len() && matches!(bytes[end], b'+' | b'-') {
                    end += 1;
                }
                if end < bytes.len() && bytes[end].is_ascii_digit() {
                    while end < bytes.len() && bytes[end].is_ascii_digit() {
                        end += 1;
                    }
                } else {
                    end = e_pos;
                }
            }
            tokens.push(Token::new(&rest[..end]));
            position += end;
            continue;
        }

        if character.is_ascii_digit() {
            let end = if options.cpp_raw_strings {
                let bytes = rest.as_bytes();
                let mut end = 0;
                while end < bytes.len() && bytes[end].is_ascii_digit() {
                    end += 1;
                }
                if end < bytes.len() && bytes[end] == b'.' {
                    end += 1;
                    while end < bytes.len() && bytes[end].is_ascii_digit() {
                        end += 1;
                    }
                    if end < bytes.len() && matches!(bytes[end], b'e' | b'E') {
                        let e_pos = end;
                        end += 1;
                        if end < bytes.len() && matches!(bytes[end], b'+' | b'-') {
                            end += 1;
                        }
                        if end < bytes.len() && bytes[end].is_ascii_digit() {
                            while end < bytes.len() && bytes[end].is_ascii_digit() {
                                end += 1;
                            }
                        } else {
                            end = e_pos;
                        }
                    }
                    end
                } else {
                    rest.char_indices()
                        .find_map(|(index, next)| {
                            (!(next.is_ascii_alphanumeric() || matches!(next, '_' | '\'')))
                                .then_some(index)
                        })
                        .unwrap_or(rest.len())
                }
            } else if options.javascript_numbers {
                let mut end = javascript_number_end(rest);
                while let Some(next) = rest[end..].chars().next() {
                    if !is_identifier_continue(next) {
                        break;
                    }
                    end += next.len_utf8();
                }
                end
            } else if options.ruby_regex {
                rest.char_indices()
                    .find_map(|(index, next)| {
                        (!(next.is_alphanumeric() || matches!(next, '_' | '\'')))
                            .then_some(index)
                    })
                    .unwrap_or(rest.len())
            } else {
                rest.char_indices()
                    .find_map(|(index, next)| {
                        (!(next.is_ascii_alphanumeric()
                            || matches!(next, '_' | '\'')
                            || (!options.plsql && next == '.')))
                            .then_some(index)
                    })
                    .unwrap_or(rest.len())
            };
            tokens.push(Token::new(&rest[..end]));
            position += end;
            continue;
        }

        if is_identifier_start(character) {
            let end = rest
                .char_indices()
                .find_map(|(index, next)| (!is_identifier_continue(next)).then_some(index))
                .unwrap_or(rest.len());
            tokens.push(Token::new(&rest[..end]));
            position += end;
            continue;
        }

        if options.wildcard_type_arguments && character == '<' {
            if let Some(end) = match_wildcard_type_arguments(rest) {
                tokens.push(Token::new(&rest[..end]));
                position += end;
                continue;
            }
        }

        if options.c_family {
            if let Some(end) = c_family_digraph_end(rest) {
                tokens.push(Token::new(&rest[..end]));
                position += end;
                continue;
            }
        }

        let operator = OPERATORS
            .iter()
            .find(|operator| {
                let text = **operator;
                rest.starts_with(text)
                    && (options.collapse_shift_operators || (text != "<<" && text != ">>"))
                    && (!(options.plsql || options.javascript_numbers) || text != "..")
                    && !(text == "?." && rest.as_bytes().get(2).is_some_and(u8::is_ascii_digit))
            })
            .copied()
            .unwrap_or_else(|| &rest[..character.len_utf8()]);
        tokens.push(Token::new(operator));
        position += operator.len();
    }
    mark_token_spacing(source, &mut tokens[start_len..], options.javascript_numbers);
}

fn combine_javascript_optional_names(tokens: Vec<Token>) -> Vec<Token> {
    let capacity = tokens.len();
    let mut tokens = tokens.into_iter().peekable();
    let mut result: Vec<Token> = Vec::with_capacity(capacity);
    while let Some(token) = tokens.next() {
        let adjacent_name = token.text == "?"
            && !token.space_before
            && !result.is_empty()
            && {
                let previous = result.last_mut().expect("nonempty result");
                let name = !previous.text.is_empty()
                    && previous.text.chars().all(|character| {
                        character.is_alphanumeric() || character == '_'
                    });
                name || previous.text.starts_with('\"') || previous.text.starts_with('\'')
            };
        if adjacent_name {
            let mut pending = Vec::new();
            while tokens.peek().is_some_and(|next| {
                next.is_whitespace() || next.is_newline()
            }) {
                pending.push(tokens.next().expect("peeked token"));
            }
            if tokens.peek().is_none_or(|next| {
                matches!(next.text.as_str(), ":" | "," | ")")
            }) {
                result.last_mut().expect("nonempty result").text.push('?');
                result.append(&mut pending);
                continue;
            }
            result.push(token);
            result.append(&mut pending);
            continue;
        }
        result.push(token);
    }
    result
}

fn has_operator_slash(source: &str) -> bool {
    if !source.contains('/') {
        return false;
    }
    for (index, character) in source.char_indices() {
        if !matches!(character, '+' | '<' | '>' | '/') {
            continue;
        }
        let after = index + character.len_utf8();
        if character != '/' && source[after..].starts_with('/') {
            let end = after + 1;
            if !source[end..].starts_with(['*', '/']) {
                return true;
            }
        }
        let mut cursor = after;
        while let Some(end) = operator_trivia_end(source, cursor) {
            cursor = end;
            if source[cursor..].starts_with('/') {
                let slash_end = cursor + 1;
                if !source[slash_end..].starts_with(['*', '/']) {
                    return true;
                }
            }
        }
    }
    false
}

fn operator_trivia_end(source: &str, position: usize) -> Option<usize> {
    let character = source[position..].chars().next()?;
    if character.is_whitespace() || character == '\u{feff}' {
        return Some(position + character.len_utf8());
    }
    let rest = &source[position..];
    if rest.starts_with("/*") {
        return Some(position + 2 + rest[2..].find("*/")? + 2);
    }
    if rest.starts_with("//") {
        for (offset, character) in rest[2..].char_indices() {
            if matches!(character, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
                return Some(position + 2 + offset + character.len_utf8());
            }
        }
    }
    None
}

fn after_jump_statement(tokens: &[Token]) -> bool {
    let Some(previous) = previous_code_index(tokens, tokens.len()) else {
        return false;
    };
    if !tokens[previous + 1..]
        .iter()
        .any(|token| token.is_newline() || token.newline_count() > 0)
    {
        return false;
    }
    if matches!(tokens[previous].text.as_str(), "break" | "continue") {
        return jump_receiver_allowed(tokens, previous);
    }

    let mut label_start = previous;
    while label_start > 0 {
        let prior = label_start - 1;
        if !tokens[prior].is_code() || tokens[prior].text.trim().is_empty() {
            break;
        }
        label_start = prior;
    }
    let Some(jump) = previous_code_index(tokens, label_start) else {
        return false;
    };
    if !matches!(tokens[jump].text.as_str(), "break" | "continue")
        || tokens[jump + 1..label_start]
            .iter()
            .any(|token| token.is_newline() || token.newline_count() > 0)
    {
        return false;
    }
    let mut label = String::new();
    for token in &tokens[label_start..=previous] {
        if !token.is_code() {
            return false;
        }
        label.push_str(&token.text);
    }
    valid_jump_label(&label) && jump_receiver_allowed(tokens, jump)
}

fn jump_receiver_allowed(tokens: &[Token], jump: usize) -> bool {
    let Some(receiver) = previous_code_index(tokens, jump) else {
        return true;
    };
    let text = &tokens[receiver].text;
    !text.ends_with('.') && !text.ends_with('#')
}

fn valid_jump_label(label: &str) -> bool {
    let mut characters = label.chars().peekable();
    while let Some(character) = characters.next() {
        if character == '\\' {
            if characters.next() != Some('u') {
                return false;
            }
            if characters.peek() == Some(&'{') {
                characters.next();
                let mut digits = 0;
                let mut closed = false;
                while let Some(&next) = characters.peek() {
                    if next == '}' {
                        characters.next();
                        closed = true;
                        break;
                    }
                    if !next.is_ascii_hexdigit() {
                        return false;
                    }
                    digits += 1;
                    characters.next();
                }
                if digits == 0 || !closed {
                    return false;
                }
            } else {
                for _ in 0..4 {
                    if !characters
                        .next()
                        .is_some_and(|character| character.is_ascii_hexdigit())
                    {
                        return false;
                    }
                }
            }
        } else if character.is_ascii()
            && !(character.is_alphanumeric() || matches!(character, '_' | '$'))
        {
            return false;
        }
    }
    true
}

fn ruby_unbalanced_interpolation(text: &str) -> bool {
    let Some(start) = text.find("#{") else {
        return false;
    };
    let mut depth = 0_usize;
    let mut quote = None;
    let mut escaped = false;
    for character in text[start + 2..].chars() {
        if escaped {
            escaped = false;
            continue;
        }
        if character == '\\' {
            escaped = true;
            continue;
        }
        if let Some(delimiter) = quote {
            if character == delimiter {
                quote = None;
            }
            continue;
        }
        if matches!(character, '\'' | '"') {
            quote = Some(character);
        } else if character == '{' {
            depth += 1;
        } else if character == '}' {
            if depth == 0 {
                return false;
            }
            depth -= 1;
            if depth == 0 {
                return false;
            }
        }
    }
    true
}

fn ruby_method_append(tokens: &[Token], shift: usize) -> bool {
    let mut cursor = shift;
    let mut continued = false;
    while cursor > 0 {
        cursor -= 1;
        let token = &tokens[cursor];
        if token.is_whitespace() || token.is_comment() || token.is_newline() {
            continue;
        }
        if token.text == "\\" && !continued {
            continued = true;
            continue;
        }
        return matches!(token.text.as_str(), "." | ":" | "::");
    }
    false
}

fn jsx_closing_tag_end(rest: &str) -> Option<usize> {
    let after = rest.strip_prefix('/')?;
    if after.starts_with('>') {
        return Some(2);
    }
    let mut characters = after.chars();
    if !characters
        .next()
        .is_some_and(|character| character.is_alphabetic() || matches!(character, '_' | '$'))
    {
        return None;
    }
    for (index, character) in after.char_indices() {
        match character {
            '>' => return Some(index + 2),
            '/' | '=' | '\'' | '"' | '`' | '{' | '}' => return None,
            character
                if character.is_alphanumeric()
                    || character.is_whitespace()
                    || matches!(character, '_' | '$' | '.' | ':' | '-') => {}
            _ => return None,
        }
    }
    None
}

fn jsx_closing_tag_offset(text: &str) -> Option<usize> {
    let mut offset = 0;
    while let Some(relative) = text[offset..].find("</") {
        let start = offset + relative;
        if jsx_closing_tag_end(&text[start + 1..]).is_some() {
            return Some(start);
        }
        offset = start + 2;
    }
    None
}

fn regex_allowed(tokens: &[Token], jsx: bool, ruby: bool) -> bool {
    let Some((previous_index, previous)) = tokens
        .iter()
        .enumerate()
        .rev()
        .find(|(_, token)| {
            token.is_code() && !token.text.trim().is_empty() && token.text != "\u{feff}"
        })
    else {
        return true;
    };
    let previous_previous = previous_code_index(tokens, previous_index);
    let text = previous.text.as_str();
    if text.starts_with('#') && text.len() > 1 {
        return false;
    }
    if text == "/" {
        return previous_previous.is_some_and(|index| {
            (is_operand_end(&tokens[index])
                && !matches!(
                    tokens[index].text.as_str(),
                    "await" | "default" | "extends" | "yield"
                )) || (tokens[index].text == ">" && has_matching_angle(tokens, index))
        });
    }
    if ruby
        && text == "<"
        && previous_previous.is_some_and(|index| tokens[index].text == "<")
        && ruby_method_append(tokens, previous_previous.expect("Ruby shift"))
    {
        return false;
    }
    if previous_previous.is_some_and(|index| tokens[index].text == "/") {
        return false;
    }
    if previous.kind == TokenKind::Regex
        || text.starts_with('"')
        || text.starts_with('\'')
        || text.starts_with('`')
        || text.chars().next().is_some_and(|character| character.is_ascii_digit())
        || (text.starts_with('.')
            && text.chars().nth(1).is_some_and(|character| character.is_ascii_digit()))
    {
        return false;
    }
    if text == ")" {
        return !jsx && closes_control_header(tokens, previous_index);
    }
    if jsx && text == "+" {
        return false;
    }
    if text == ">" && has_matching_angle(tokens, previous_index) {
        return false;
    }
    if text == "!" {
        return !previous_previous.is_some_and(|index| is_operand_end(&tokens[index]));
    }
    if matches!(text, "]" | "}" | "++" | "--" | "." | "?.") {
        return false;
    }
    if previous_previous.is_some_and(|index| {
        matches!(tokens[index].text.as_str(), "." | "?.")
            && !dot_ends_number_before_newline(tokens, index, previous_index)
    }) {
        return false;
    }
    if text.chars().next().is_some_and(is_identifier_start) {
        if ruby
            && matches!(
                text,
                "if" | "unless" | "while" | "until" | "for" | "case" | "when"
                    | "and" | "or" | "not" | "then" | "else" | "elsif" | "do"
                    | "begin" | "ensure" | "in"
            )
        {
            return true;
        }
        if text == "in" {
            return true;
        }
        if text == "of" {
            return inside_for_header(tokens, previous_index);
        }
        if member_access_before(tokens, previous_index) || unicode_identifier_suffix(tokens, previous_index) {
            return false;
        }
        if text == "yield" {
            let generator_scope = inside_generator(tokens, previous_index);
            if !generator_scope && function_parameter_named(tokens, previous_index, text) {
                return false;
            }
            let delegated = previous_previous.is_some_and(|star| {
                tokens[star].text == "*"
                    && previous_code_index(tokens, star)
                        .is_some_and(|before| tokens[before].text == "yield")
            });
            if delegated && generator_scope {
                return true;
            }
            let type_close = previous_previous.is_some_and(|index| {
                tokens[index].text == ">" && has_matching_angle(tokens, index)
            });
            return !previous_previous.is_some_and(|index| {
                is_binary_operator(&tokens[index].text) && !type_close
            });
        }
        if text == "await" {
            if function_parameter_named(tokens, previous_index, text) {
                return false;
            }
            return async_context(tokens, previous_index);
        }
        return matches!(
            text,
            "return" | "throw" | "case" | "delete" | "void" | "typeof" | "instanceof"
                | "new" | "else" | "do"
        );
    }
    true
}

fn dot_ends_number_before_newline(tokens: &[Token], dot: usize, next_code: usize) -> bool {
    if tokens[dot].text != "." {
        return false;
    }
    let has_nl = tokens[dot + 1..next_code]
        .iter()
        .any(|t| t.is_newline() || t.text.contains('\n'));
    if !has_nl {
        return false;
    }
    previous_code_index(tokens, dot).is_some_and(|num| {
        let s = tokens[num].text.as_str();
        s.chars().next().is_some_and(|c| c.is_ascii_digit())
            && s.chars().all(|c| c.is_ascii_digit() || c == '_')
    })
}

fn member_access_before(tokens: &[Token], before: usize) -> bool {
    previous_code_index(tokens, before).is_some_and(|previous| {
        matches!(tokens[previous].text.as_str(), "." | "?." | "#")
            && !dot_ends_number_before_newline(tokens, previous, before)
    })
}

fn unicode_identifier_suffix(tokens: &[Token], before: usize) -> bool {
    let Some(close) = previous_code_index(tokens, before) else {
        return false;
    };
    if tokens[close].text == "}" {
        let Some(digits) = previous_code_index(tokens, close) else {
            return false;
        };
        if !is_hex_token(&tokens[digits]) {
            return false;
        }
        let Some(open) = previous_code_index(tokens, digits) else {
            return false;
        };
        if tokens[open].text != "{" {
            return false;
        }
        let Some(u) = previous_code_index(tokens, open) else {
            return false;
        };
        if tokens[u].text != "u" {
            return false;
        }
        return previous_code_index(tokens, u)
            .is_some_and(|slash| tokens[slash].text == "\\");
    }
    if !is_hex_token(&tokens[close]) {
        return false;
    }
    let Some(u) = previous_code_index(tokens, close) else {
        return false;
    };
    if tokens[u].text != "u" {
        return false;
    }
    previous_code_index(tokens, u).is_some_and(|slash| tokens[slash].text == "\\")
}

fn is_hex_token(token: &Token) -> bool {
    !token.text.is_empty()
        && token
            .text
            .chars()
            .all(|character| character.is_ascii_hexdigit())
}

fn async_context(tokens: &[Token], before: usize) -> bool {
    for index in (0..before).rev() {
        if !tokens[index].is_code() {
            continue;
        }
        match tokens[index].text.as_str() {
            "function" => {
                return previous_code_index(tokens, index)
                    .is_some_and(|previous| tokens[previous].text == "async");
            }
            "=>" => {
                let mut cursor = index;
                for _ in 0..32 {
                    let Some(previous) = previous_code_index(tokens, cursor) else {
                        return false;
                    };
                    if tokens[previous].text == "async" {
                        return true;
                    }
                    if matches!(tokens[previous].text.as_str(), ";" | "{" | "}") {
                        return false;
                    }
                    cursor = previous;
                }
                return false;
            }
            _ => {}
        }
    }
    false
}

fn previous_code_index(tokens: &[Token], before: usize) -> Option<usize> {
    (0..before).rev().find(|index| {
        tokens[*index].is_code()
            && !tokens[*index].text.trim().is_empty()
            && tokens[*index].text != "\u{feff}"
    })
}

fn is_operand_end(token: &Token) -> bool {
    if token.text.starts_with('#') && token.text.len() > 1 {
        return true;
    }
    if token.kind == TokenKind::Regex
        || token.text.starts_with('"')
        || token.text.starts_with('\'')
        || token.text.starts_with('`')
        || token.text.chars().next().is_some_and(|character| character.is_ascii_digit())
        || matches!(token.text.as_str(), ")" | "]" | "}" | "++" | "--")
    {
        return true;
    }
    token.text.chars().next().is_some_and(is_identifier_start)
        && !matches!(
            token.text.as_str(),
            "return" | "throw" | "case" | "delete" | "void" | "typeof" | "instanceof"
                | "in" | "of" | "new" | "yield" | "await" | "else" | "do"
        )
}

fn is_binary_operator(text: &str) -> bool {
    matches!(
        text,
        ">" | "<" | "/" | "*" | "%" | "+" | "-" | "&&" | "||" | "??" | "=="
            | "===" | "!=" | "!==" | "<=" | ">=" | "in" | "instanceof" | "of"
    )
}

#[derive(Clone, Copy)]
struct FunctionScopePending {
    generator: bool,
    parameters: bool,
    parameter_depth: i64,
    await_body: bool,
}

#[derive(Default)]
struct GeneratorScope {
    depth: i64,
    braces: Vec<bool>,
    arrows: Vec<i64>,
    pending: Option<FunctionScopePending>,
}

impl GeneratorScope {
    fn read(&mut self, tokens: &[Token], index: usize) {
        let text = tokens[index].text.as_str();
        if text == "function" {
            self.pending = Some(FunctionScopePending {
                generator: false,
                parameters: false,
                parameter_depth: 0,
                await_body: false,
            });
            return;
        }
        if let Some(mut pending) = self.pending {
            if pending.await_body && text == "{" {
                self.braces.push(pending.generator);
                self.depth += 1;
                self.pending = None;
                return;
            }
            if pending.await_body && text == "=>" {
                self.pending = None;
                self.arrows.push(self.depth);
                return;
            }
            if pending.parameters && text == "=>" {
                return;
            }
            if !pending.parameters && !pending.await_body && text == "*" {
                pending.generator = true;
                self.pending = Some(pending);
                return;
            }
            if !pending.parameters && !pending.await_body && text == "(" {
                pending.parameters = true;
                pending.parameter_depth = self.depth + 1;
                self.pending = Some(pending);
                self.depth += 1;
                return;
            }
            if pending.parameters && text == ")" && self.depth == pending.parameter_depth {
                pending.parameters = false;
                pending.await_body = true;
                self.pending = Some(pending);
                self.depth -= 1;
                self.end_arrows(self.depth + 1);
                return;
            }
            if text == ";" {
                self.pending = None;
                self.end_arrows(self.depth);
                return;
            }
        }
        match text {
            "(" => {
                let control = previous_code_index(tokens, index).is_some_and(|previous| {
                    matches!(
                        tokens[previous].text.as_str(),
                        "if" | "for" | "while" | "switch" | "catch" | "with"
                    )
                });
                if control {
                    self.end_arrows(self.depth);
                }
                if self.pending.is_none() && method_parameters(tokens, index) {
                    self.pending = Some(FunctionScopePending {
                        generator: false,
                        parameters: true,
                        parameter_depth: self.depth + 1,
                        await_body: false,
                    });
                }
                self.depth += 1;
            }
            "[" => self.depth += 1,
            "{" => {
                let inherited = self.in_generator();
                self.braces.push(inherited);
                self.depth += 1;
            }
            ")" | "]" => {
                self.depth = (self.depth - 1).max(0);
                self.end_arrows(self.depth + 1);
            }
            "}" => {
                self.depth = (self.depth - 1).max(0);
                self.braces.pop();
                self.end_arrows(self.depth + 1);
            }
            "," | ";" => self.end_arrows(self.depth),
            "=>" => self.arrows.push(self.depth),
            _ => {}
        }
    }

    fn end_arrows(&mut self, depth: i64) {
        while self.arrows.last().is_some_and(|arrow| *arrow >= depth) {
            self.arrows.pop();
        }
    }

    fn in_generator(&self) -> bool {
        self.braces.last().copied().unwrap_or(false) && self.arrows.is_empty()
    }
}

fn inside_generator(tokens: &[Token], before: usize) -> bool {
    let mut scope = GeneratorScope::default();
    for index in 0..before {
        if tokens[index].is_code() && !tokens[index].text.trim().is_empty() {
            scope.read(tokens, index);
        }
    }
    scope.in_generator()
}

fn method_parameters(tokens: &[Token], open: usize) -> bool {
    let Some(name) = previous_code_index(tokens, open) else {
        return false;
    };
    let text = tokens[name].text.as_str();
    if matches!(
        text,
        "if" | "for" | "while" | "switch" | "catch" | "with" | "function" | "return"
            | "typeof" | "new" | "await" | "yield" | "else" | "do"
    ) {
        return false;
    }
    if !text.chars().next().is_some_and(|character| {
        character.is_alphabetic() || matches!(character, '_' | '$' | '\'' | '"')
    }) {
        return false;
    }
    previous_code_index(tokens, name).is_some_and(|before| {
        matches!(tokens[before].text.as_str(), "{" | "," | ";")
    })
}

fn function_parameter_named(tokens: &[Token], before: usize, name: &str) -> bool {
    for function in (0..before).rev() {
        if !tokens[function].is_code() || tokens[function].text != "function" {
            continue;
        }
        let Some(open) = (function + 1..before).find(|index| tokens[*index].text == "(") else {
            return false;
        };
        let mut depth = 0_usize;
        for index in open..before {
            match tokens[index].text.as_str() {
                "(" => depth += 1,
                ")" => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return (open + 1..index).any(|parameter| tokens[parameter].text == name);
                    }
                }
                _ => {}
            }
        }
        return false;
    }
    false
}

fn has_matching_angle(tokens: &[Token], close: usize) -> bool {
    let (matched, used_advanced) = read_type_arguments_tokens(tokens, close, true);
    if matched || !used_advanced {
        return matched;
    }
    read_type_arguments_tokens(tokens, close, false).0
}

fn read_type_arguments_tokens(
    tokens: &[Token],
    close: usize,
    track_templates: bool,
) -> (bool, bool) {
    let mut angles: usize = 1;
    let mut group_depth: usize = 0;
    let mut conditional_types: usize = 0;
    let mut type_parameter_depths: Vec<usize> = Vec::new();
    let mut requires_assertion = false;

    let mut idx = close;
    while idx > 0 {
        idx -= 1;
        if !tokens[idx].is_code() {
            continue;
        }
        let text = tokens[idx].text.as_str();
        if text == "`" {
            // Skip backwards to matching template opening backtick (handling nested `${...}` templates).
            if let Some(open_bt) = find_matching_template_backtick_rev(tokens, idx, track_templates) {
                if track_templates && open_bt.1 {
                    requires_assertion = true;
                }
                idx = open_bt.0;
                continue;
            } else {
                break;
            }
        }
        match text {
            ")" | "]" | "}" => {
                group_depth += 1;
            }
            "(" | "[" | "{" | "${" => {
                if group_depth == 0 {
                    break;
                }
                group_depth -= 1;
            }
            _ if group_depth > 0 => {}
            "=>" => {
                if track_templates && !type_parameter_depths.contains(&(angles + 1)) {
                    type_parameter_depths.push(angles + 1);
                }
            }
            ">" => {
                angles += 1;
            }
            "<" => {
                type_parameter_depths.retain(|&d| d != angles);
                angles -= 1;
                if angles == 0 {
                    let matched = conditional_types == 0
                        && (!requires_assertion || starts_asserted_type_tokens(tokens, idx));
                    return (matched, requires_assertion);
                }
            }
            "=" if type_parameter_depths.contains(&angles) => {
                requires_assertion = true;
            }
            ";" | "=" | "+" | "*" | "/" | "%" | "!" | "^" | "~" | "&&" | "||" | "??" | "?." => {
                break;
            }
            "?" => {
                conditional_types += 1;
            }
            "extends" if conditional_types > 0 => {
                conditional_types -= 1;
            }
            _ => {}
        }
    }
    (false, requires_assertion)
}

/// Finds the opening backtick matching `tokens[close_bt] == "`"`.
/// Returns `Some((open_index, crossed_nested_template))`.
fn find_matching_template_backtick_rev(
    tokens: &[Token],
    close_bt: usize,
    track_nested: bool,
) -> Option<(usize, bool)> {
    let mut brace_depth: usize = 0;
    let mut nested = false;
    let mut idx = close_bt;
    while idx > 0 {
        idx -= 1;
        if !tokens[idx].is_code() {
            continue;
        }
        let text = tokens[idx].text.as_str();
        if text == "}" {
            brace_depth += 1;
        } else if text == "${" {
            brace_depth = brace_depth.saturating_sub(1);
        } else if text == "`" {
            if brace_depth == 0 {
                return Some((idx, nested));
            }
        } else if brace_depth > 0 && text.contains('`') {
            // Opaque interpolation token containing a nested template literal (e.g. `` `?${x}` ``).
            nested = true;
            if !track_nested {
                // Without nested-template tracking, Python's raw `_quoted_start` stops at the
                // inner backtick and exposes operators (`?`, `=`, `(`, `)`, etc.) inside the
                // interpolation; reject if it contains non-type syntax.
                let has_non_type = text.contains('?')
                    || text.contains('=')
                    || text.contains(';')
                    || text.contains('(')
                    || text.contains(')')
                    || text.contains('!')
                    || text.contains("&&")
                    || text.contains("||");
                if has_non_type {
                    return None;
                }
            }
        }
    }
    None
}

fn starts_asserted_type_tokens(tokens: &[Token], opener: usize) -> bool {
    let Some(mut end) = previous_code_index(tokens, opener) else {
        return false;
    };
    if tokens[end + 1..opener]
        .iter()
        .any(|t| t.is_newline() || t.text.contains('\n'))
    {
        return false;
    }
    let mut type_name = String::new();
    loop {
        let word = tokens[end].text.as_str();
        if !word.chars().next().is_some_and(is_identifier_start) {
            return false;
        }
        if type_name.is_empty() {
            type_name = word.to_owned();
        }
        let Some(before) = previous_code_index(tokens, end) else {
            return false;
        };
        if tokens[before].text != "." {
            end = before;
            break;
        }
        let Some(prev_seg) = previous_code_index(tokens, before) else {
            return false;
        };
        end = prev_seg;
    }
    let operator = tokens[end].text.as_str();
    let non_generic = matches!(
        type_name.as_str(),
        "any"
            | "unknown"
            | "never"
            | "number"
            | "bigint"
            | "boolean"
            | "string"
            | "symbol"
            | "object"
            | "void"
            | "undefined"
            | "null"
            | "this"
            | "true"
            | "false"
    );
    let receiver_ok = previous_code_index(tokens, end)
        .is_none_or(|r| !matches!(tokens[r].text.as_str(), "." | "#"));
    matches!(operator, "as" | "satisfies") && !non_generic && receiver_ok
}

fn closes_control_header(tokens: &[Token], close: usize) -> bool {
    let mut depth = 1_usize;
    for index in (0..close).rev() {
        if !tokens[index].is_code() {
            continue;
        }
        match tokens[index].text.as_str() {
            ")" => depth += 1,
            "(" => {
                depth -= 1;
                if depth == 0 {
                    return previous_code_index(tokens, index).is_some_and(|keyword| {
                        !tokens[keyword].member_name
                            && !member_access_before(tokens, keyword)
                            && matches!(
                                tokens[keyword].text.as_str(),
                                "if" | "for" | "while" | "switch" | "catch" | "with"
                            )
                    });
                }
            }
            ";" | "{" | "}" => return false,
            _ => {}
        }
    }
    false
}

fn inside_for_header(tokens: &[Token], before: usize) -> bool {
    let mut depth = 0_usize;
    for index in (0..before).rev() {
        if !tokens[index].is_code() {
            continue;
        }
        match tokens[index].text.as_str() {
            ")" => depth += 1,
            "(" => {
                if depth == 0 {
                    return previous_code_index(tokens, index).is_some_and(|keyword| {
                        if tokens[keyword].text == "for" {
                            return true;
                        }
                        tokens[keyword].text == "await"
                            && previous_code_index(tokens, keyword).is_some_and(|before| {
                                tokens[before].text == "for"
                            })
                    });
                }
                depth -= 1;
            }
            ";" | "{" | "}" if depth == 0 => return false,
            _ => {}
        }
    }
    false
}

pub(crate) fn regex_end(source: &str) -> Option<usize> {
    if !source.starts_with('/') {
        return None;
    }
    let mut escaped = false;
    let mut character_class = false;
    let mut position = 1;
    while position < source.len() {
        let character = source[position..].chars().next()?;
        if matches!(character, '\n' | '\r') {
            return None;
        }
        if escaped {
            escaped = false;
            position += character.len_utf8();
            continue;
        }
        if character == '\\' {
            escaped = true;
            position += 1;
            continue;
        }
        if character == '[' {
            character_class = true;
            position += 1;
            continue;
        }
        if character == ']' {
            character_class = false;
            position += 1;
            continue;
        }
        if character == '/' && !character_class {
            position += 1;
            while position < source.len() {
                let flag = source[position..].chars().next()?;
                if !flag.is_ascii_alphabetic() {
                    break;
                }
                position += flag.len_utf8();
            }
            return Some(position);
        }
        position += character.len_utf8();
    }
    None
}

fn mark_token_spacing(source: &str, tokens: &mut [Token], javascript: bool) {
    let mut position = 0;
    for token in tokens.iter_mut() {
        let Some(relative) = source[position..].find(&token.text) else {
            continue;
        };
        let start = position + relative;
        let space_before = source[..start]
            .chars()
            .next_back()
            .is_some_and(char::is_whitespace);
        position = start + token.text.len();
        let member_key = javascript
            && matches!(
                token.text.as_str(),
                "if" | "elseif" | "for" | "while" | "switch" | "catch" | "case"
                    | "else" | "do" | "try" | "finally" | "break" | "continue" | "with" | "new"
            )
            && source[position..].trim_start().starts_with(':');
        if member_key {
            *token = Token::member(token.text.clone());
        }
        token.space_before = space_before;
    }
    if !javascript {
        return;
    }
    let mut previous_was_dot = false;
    let mut previous_was_numeric = false;
    let mut dot_after_numeric = false;
    let mut newline_since_code = false;
    for token in tokens.iter_mut() {
        if !token.is_code() {
            if token.is_newline() || token.newline_count() > 0 {
                newline_since_code = true;
            }
            continue;
        }
        let text = token.text.clone();
        let member_keyword = matches!(
            text.as_str(),
            "if" | "elseif" | "for" | "while" | "switch" | "catch" | "case"
                | "else" | "do" | "try" | "finally" | "break" | "continue" | "with" | "new"
        );
        if previous_was_dot && member_keyword && !(newline_since_code && dot_after_numeric) {
            *token = Token::member(text.clone());
        }
        if text == "." || text == "?." {
            dot_after_numeric = previous_was_numeric;
        }
        previous_was_dot = text == "." || text == "?.";
        previous_was_numeric = text
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_digit())
            && text
                .chars()
                .all(|character| character.is_ascii_digit() || character == '_');
        newline_since_code = false;
    }
}

fn mark_spaced_javascript_optional_tokens(tokens: &mut [Token]) {
    for index in 0..tokens.len() {
        if tokens[index].text != "?" || !tokens[index].is_code() {
            continue;
        }
        let Some(previous) = previous_code_index(tokens, index) else {
            continue;
        };
        let name = tokens[previous].text.chars().next().is_some_and(is_identifier_start)
            && tokens[previous].text.chars().all(is_identifier_continue);
        let quoted = tokens[previous].text.starts_with(['\"', '\'']);
        let next = (index + 1..tokens.len()).find(|next| {
            tokens[*next].is_code() && !tokens[*next].text.trim().is_empty()
        });
        let mapped_modifier = matches!(tokens[previous].text.as_str(), "]" | "+" | "-")
            && next.is_some_and(|next| tokens[next].text == ":");
        let nullable_type = (name || quoted)
            && next.is_some_and(|next| tokens[next].text == ">");
        if mapped_modifier
            || nullable_type
            || ((name || quoted)
                && next.is_some_and(|next| matches!(tokens[next].text.as_str(), ":" | "," | ")")))
        {
            tokens[index].optional = true;
        }
    }
}

fn block_comment_end(source: &str, nested: bool) -> usize {
    if !nested {
        return source
            .find("*/")
            .map(|index| index + 2)
            .unwrap_or(source.len());
    }
    let mut depth = 1;
    let mut position = 2;
    while position < source.len() && depth > 0 {
        let rest = &source[position..];
        if rest.starts_with("/*") {
            depth += 1;
            position += 2;
        } else if rest.starts_with("*/") {
            depth -= 1;
            position += 2;
        } else {
            position += rest.chars().next().expect("nonempty").len_utf8();
        }
    }
    position
}

fn cpp_raw_string_end(source: &str) -> Option<usize> {
    for opening in ["u8R\"", "uR\"", "UR\"", "LR\"", "R\""] {
        let Some(rest) = source.strip_prefix(opening) else {
            continue;
        };
        let mut delimiter_end = 0;
        let mut delimiter_chars = 0;
        let content_start = loop {
            let character = rest[delimiter_end..].chars().next()?;
            if character == '(' {
                break delimiter_end + 1;
            }
            if character.is_whitespace()
                || matches!(character, ')' | '\\')
                || delimiter_chars == 16
            {
                return None;
            }
            delimiter_chars += 1;
            delimiter_end += character.len_utf8();
        };
        let delimiter = &rest[..delimiter_end];
        let mut search = content_start;
        while let Some(relative) = rest[search..].find(')') {
            let close = search + relative;
            let after_close = close + 1;
            if rest[after_close..].starts_with(delimiter) {
                let quote = after_close + delimiter.len();
                if rest[quote..].starts_with('"') {
                    return Some(opening.len() + quote + 1);
                }
            }
            search = after_close;
        }
        return None;
    }
    None
}

fn plsql_alternative_quote_end(source: &str) -> Option<usize> {
    let bytes = source.as_bytes();
    let mut prefix = usize::from(matches!(bytes.first().copied(), Some(b'n' | b'N')));
    if !matches!(bytes.get(prefix).copied(), Some(b'q' | b'Q')) {
        return None;
    }
    prefix += 1;
    if bytes.get(prefix).copied() != Some(b'\'') {
        return None;
    }
    let opening = prefix + 1;
    let first = source[opening..].chars().next()?;
    if first.is_whitespace() {
        return None;
    }
    let (body_start, closing) = match first {
        '[' => (opening + 1, "]'"),
        '{' => (opening + 1, "}'"),
        '(' => (opening + 1, ")'"),
        '<' => (opening + 1, ">'"),
        _ => {
            let body_start = opening + first.len_utf8();
            let mut search = body_start;
            while let Some(relative) = source[search..].find(first) {
                let close = search + relative;
                let after = close + first.len_utf8();
                if source[after..].starts_with('\'') {
                    return Some(after + 1);
                }
                search = after;
            }
            return None;
        }
    };
    let relative = source[body_start..].find(closing)?;
    Some(body_start + relative + closing.len())
}

fn string_end(source: &str, options: TokenizeOptions) -> Option<usize> {
    let first = source.chars().next()?;
    if first == '`' && !options.backtick_strings {
        return None;
    }
    if first != '"' && first != '\'' && first != '`' {
        return None;
    }
    if options.triple_quotes && source.len() >= 3 {
        let quote = &source[..first.len_utf8()];
        let delimiter = quote.repeat(3);
        if source.starts_with(&delimiter) {
            let start = delimiter.len();
            if let Some(end) = source[start..].find(&delimiter) {
                return Some(start + end + delimiter.len());
            }
        }
    }
    delimited_string_end(source, first)
}

fn delimited_string_end(source: &str, delimiter: char) -> Option<usize> {
    let mut position = delimiter.len_utf8();
    while position < source.len() {
        let rest = &source[position..];
        let character = rest.chars().next().expect("nonempty");
        if character == '\\' {
            position += character.len_utf8();
            if position < source.len() {
                position += source[position..]
                    .chars()
                    .next()
                    .expect("nonempty")
                    .len_utf8();
            }
            continue;
        }
        position += character.len_utf8();
        if character == delimiter {
            return Some(position);
        }
    }
    None
}

fn is_identifier_start(character: char) -> bool {
    character.is_alphabetic() || character == '_' || character == '$'
}

fn is_identifier_continue(character: char) -> bool {
    character.is_alphanumeric() || character == '_' || character == '$'
}

const OPERATORS: &[&str] = &[
    "<<=", ">>=", "===", "!==", "...", "??=", "||", "&&", "??", "==", "!=", "<=", ">=",
    "->", "=>", "++", "--", "+=", "-=", "*=", "/=", "^=", "&=", "|=", ":=", "::", "**",
    "<<", ">>", "..", "+", "-", "*", "/", "%", "^", "&", "|", "<", ">", "=", "!", "?.", "?",
    ":", ".", ",", ";", "(", ")", "[", "]", "{", "}", "@", "#", "\\", "~",
];
