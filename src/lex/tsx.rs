use crate::core::token_meta::TokenKind;
use crate::lex::template;
use crate::lex::types::{Token, TokenizeOptions};

pub(crate) fn tokenize_jsx(
    tokens: Vec<Token>,
    tokenize_nested: fn(&str) -> Vec<Token>,
) -> Vec<Token> {
    let tokens = group_regex_jsx_text(tokens);
    let tokens = repair_atomic_templates(tokens, tokenize_nested);
    let limit = tokens.len();
    let mut parser = JsxParser {
        tokens,
        index: 0,
        output: Vec::new(),
        limit,
        tokenize_nested,
    };
    parser.run_code(0, limit);
    parser.output
}

fn group_regex_jsx_text(tokens: Vec<Token>) -> Vec<Token> {
    let mut result = Vec::with_capacity(tokens.len());
    let mut index = 0;
    while index < tokens.len() {
        if let Some(close) = regex_text_close(&tokens, index) {
            let mut text = String::new();
            for token in &tokens[index..=close] {
                text.push_str(&token.text);
            }
            let mut combined = Token::new(text);
            combined.space_before = tokens[index].space_before;
            result.push(combined);
            index = close + 1;
        } else {
            result.push(tokens[index].clone());
            index += 1;
        }
    }
    result
}

fn regex_text_close(tokens: &[Token], start: usize) -> Option<usize> {
    if start + 2 >= tokens.len()
        || tokens[start].text != "<"
        || !is_name_start(&tokens[start + 1])
        || tokens[start + 2].text != ">"
    {
        return None;
    }
    for index in start + 3..tokens.len() {
        let token = &tokens[index];
        if token.kind == TokenKind::Code && token.text == "<" || token.text == "{" {
            return None;
        }
        if token.kind == TokenKind::Regex {
            if !token.text.starts_with("/{") && token.text.contains("</") {
                return tokens
                    .get(index + 1)
                    .is_some_and(|next| next.text == ">")
                    .then_some(index + 1);
            }
            return None;
        }
    }
    None
}

fn repair_atomic_templates(
    mut tokens: Vec<Token>,
    tokenize_nested: fn(&str) -> Vec<Token>,
) -> Vec<Token> {
    for token in &mut tokens {
        if !token.interpolation_tokens.is_empty()
            || !token.text.starts_with('`')
            || !token.text.ends_with('`')
            || !token.text.contains("${")
        {
            continue;
        }
        let options = TokenizeOptions {
            regex_literals: true,
            backtick_strings: true,
            jsx_regex: true,
            javascript_numbers: true,
            wildcard_type_arguments: true,
            ..TokenizeOptions::default()
        };
        if let Some(scanned) = template::tokenize_atomic(&token.text, options, tokenize_nested)
            .into_iter()
            .next()
        {
            token.interpolation_tokens = scanned.interpolation_tokens;
        }
    }
    tokens
}

struct JsxParser {
    tokens: Vec<Token>,
    index: usize,
    output: Vec<Token>,
    limit: usize,
    tokenize_nested: fn(&str) -> Vec<Token>,
}

impl JsxParser {
    fn run_code(&mut self, start: usize, end: usize) {
        self.limit = end;
        let mut previous = None;
        let mut index = start;
        while index < end {
            self.index = index;
            if self.tokens[index].text == "<" && before_expression(previous.as_deref()) {
                if self.parse_element().is_some() {
                    previous = Some("jsx".to_owned());
                    index = self.index;
                    continue;
                }
                // Match Python `XMLTagWithAttrTokenizer.process_token`: when `<` in expression
                // position is followed by whitespace containing newlines before an aborted tag
                // name, those newlines are yielded before the aborted `<`.
                let mut scan = index + 1;
                let mut newlines = 0_i64;
                while scan < end
                    && (self.tokens[scan].is_whitespace() || self.tokens[scan].is_newline())
                {
                    newlines += self.tokens[scan].newline_count();
                    scan += 1;
                }
                if newlines > 0 {
                    for _ in 0..newlines {
                        self.output.push(Token::newline());
                    }
                    self.output.push(self.tokens[index].clone());
                    previous = Some("<".to_owned());
                    index = scan;
                    self.index = index;
                    continue;
                }
            }
            let token = self.tokens[index].clone();
            self.output.push(token.clone());
            if token.is_code() && !token.text.trim().is_empty() {
                previous = Some(token.text);
            }
            index += 1;
            self.index = index;
        }
        self.index = end;
    }

    fn parse_element(&mut self) -> Option<()> {
        if self.index >= self.limit || self.tokens[self.index].text != "<" {
            return None;
        }
        let start = self.index;
        let output_len = self.output.len();
        let limit = self.limit;
        let result = self.parse_element_inner();
        if result.is_none() {
            self.index = start;
            self.output.truncate(output_len);
            self.limit = limit;
        }
        result
    }

    fn parse_element_inner(&mut self) -> Option<()> {
        let mut markup = "<".to_owned();
        self.index += 1;
        if self.index >= self.limit {
            return None;
        }
        if self.tokens[self.index].text == ">" {
            self.append_markup(&mut markup, self.index);
            self.index += 1;
            return self.parse_body(&mut markup);
        }
        if !is_name_start(&self.tokens[self.index]) {
            return None;
        }
        self.consume_tag_name(&mut markup)?;
        if self.index < self.limit && self.tokens[self.index].text == "<" {
            self.consume_type_arguments(&mut markup)?;
        }
        self.parse_attributes(&mut markup)
    }

    fn consume_tag_name(&mut self, markup: &mut String) -> Option<()> {
        self.consume_name_token(markup)?;
        let mut namespace = false;
        let mut member = false;
        loop {
            if self.index >= self.limit {
                break;
            }
            match self.tokens[self.index].text.as_str() {
                "." => {
                    if namespace {
                        return None;
                    }
                    self.append_markup(markup, self.index);
                    self.index += 1;
                    self.consume_name_token(markup)?;
                    member = true;
                }
                ":" => {
                    if namespace || member {
                        return None;
                    }
                    self.append_markup(markup, self.index);
                    self.index += 1;
                    self.consume_name_token(markup)?;
                    namespace = true;
                }
                _ => break,
            }
        }
        Some(())
    }

    fn consume_attribute_name(&mut self, markup: &mut String) -> Option<()> {
        self.consume_name_token(markup)?;
        loop {
            if self.index >= self.limit {
                break;
            }
            match self.tokens[self.index].text.as_str() {
                "-" | ":" => {
                    self.append_markup(markup, self.index);
                    self.index += 1;
                    self.consume_name_token(markup)?;
                }
                "." => return None,
                _ => break,
            }
        }
        Some(())
    }

    fn consume_name_token(&mut self, markup: &mut String) -> Option<()> {
        if self.index >= self.limit || !is_name_start(&self.tokens[self.index]) {
            return None;
        }
        self.append_markup(markup, self.index);
        self.index += 1;
        Some(())
    }

    fn consume_type_arguments(&mut self, markup: &mut String) -> Option<()> {
        let mut depth = 0_usize;
        while self.index < self.limit {
            let text = self.tokens[self.index].text.as_str();
            if text == "<" {
                depth += 1;
            } else if text == ">" {
                depth = depth.saturating_sub(1);
            }
            self.append_markup(markup, self.index);
            self.index += 1;
            if depth == 0 {
                return Some(());
            }
        }
        None
    }

    fn parse_attributes(&mut self, markup: &mut String) -> Option<()> {
        loop {
            if self.index >= self.limit {
                return None;
            }
            let text = self.tokens[self.index].text.as_str();
            if text == ">" {
                self.append_markup(markup, self.index);
                self.index += 1;
                return self.parse_body(markup);
            }
            if text == "/" {
                self.append_markup(markup, self.index);
                self.index += 1;
                while self.index < self.limit && is_whitespace(&self.tokens[self.index]) {
                    self.append_markup(markup, self.index);
                    self.index += 1;
                }
                if self.index >= self.limit || self.tokens[self.index].text != ">" {
                    return None;
                }
                self.append_markup(markup, self.index);
                self.index += 1;
                self.flush_markup(markup);
                return Some(());
            }
            if text == "{" {
                self.parse_attribute_expression(markup)?;
                continue;
            }
            if is_whitespace(&self.tokens[self.index]) {
                self.append_markup(markup, self.index);
                self.index += 1;
                continue;
            }
            if !is_name_start(&self.tokens[self.index]) {
                return None;
            }
            self.consume_attribute_name(markup)?;
            while self.index < self.limit && is_whitespace(&self.tokens[self.index]) {
                self.append_markup(markup, self.index);
                self.index += 1;
            }
            if self.index < self.limit && self.tokens[self.index].text == "=" {
                self.append_markup(markup, self.index);
                self.index += 1;
                while self.index < self.limit && is_whitespace(&self.tokens[self.index]) {
                    self.append_markup(markup, self.index);
                    self.index += 1;
                }
                if self.index >= self.limit {
                    return None;
                }
                if self.tokens[self.index].text == "{" {
                    self.parse_attribute_expression(markup)?;
                    continue;
                }
                if !is_quoted(&self.tokens[self.index]) {
                    return None;
                }
                self.append_markup(markup, self.index);
                self.index += 1;
            }
        }
    }

    fn parse_attribute_expression(&mut self, markup: &mut String) -> Option<()> {
        self.append_markup(markup, self.index);
        self.index += 1;
        self.flush_markup(markup);
        let close = brace_close(&self.tokens, self.index, self.limit)?;
        let limit = self.limit;
        self.run_code(self.index, close);
        self.limit = limit;
        self.output.push(Token::jsx_attribute_end());
        self.index = close + 1;
        Some(())
    }

    fn invalid_namespace_start(&self) -> bool {
        self.index + 3 < self.limit
            && self.tokens[self.index].text == "<"
            && is_name_start(&self.tokens[self.index + 1])
            && self.tokens[self.index + 2].text == ":"
            && self.tokens[self.index + 3].text == "<"
    }

    fn recover_invalid_namespace(&mut self, markup: &mut String) {
        self.flush_markup(markup);
        for offset in 0..3 {
            self.output.push(self.tokens[self.index + offset].clone());
        }
        self.index += 3;
    }

    fn parse_body(&mut self, markup: &mut String) -> Option<()> {
        loop {
            if self.index >= self.limit {
                return None;
            }
            if self.invalid_namespace_start() {
                self.recover_invalid_namespace(markup);
                continue;
            }
            if is_plain_jsx_text(&self.tokens[self.index]) {
                self.flush_markup(markup);
                self.output.push(self.tokens[self.index].clone());
                self.index += 1;
                continue;
            }
            if self.tokens[self.index].text == "<"
                && self.index + 1 < self.limit
                && self.tokens[self.index + 1].text == "/"
            {
                return self.parse_closing_tag(markup);
            }
            if self.tokens[self.index].text == "<"
                && self.index + 1 < self.limit
                && (is_name_start(&self.tokens[self.index + 1])
                    || self.tokens[self.index + 1].text == ">")
            {
                let saved_markup = markup.clone();
                let saved_output = self.output.len();
                self.flush_markup(markup);
                if self.parse_element().is_some() {
                    continue;
                }
                self.output.truncate(saved_output);
                *markup = saved_markup;
            }
            if self.tokens[self.index].kind == TokenKind::Regex
                && self.tokens[self.index].text.starts_with("/{")
                && self.parse_regex_child(markup).is_some()
            {
                continue;
            }
            if self.tokens[self.index].text == "{" {
                self.flush_markup(markup);
                let close = brace_close(&self.tokens, self.index + 1, self.limit)?;
                self.output.push(Token::jsx_child_brace());
                self.index += 1;
                let limit = self.limit;
                self.run_code(self.index, close);
                self.limit = limit;
                self.output.push(Token::jsx_child_brace_close());
                self.index = close + 1;
                continue;
            }
            self.append_markup(markup, self.index);
            self.index += 1;
        }
    }

    fn parse_regex_child(&mut self, markup: &mut String) -> Option<()> {
        let token = self.tokens[self.index].clone();
        let (inner, suffix) = regex_child_parts(&token.text)?;
        markup.push('/');
        self.flush_markup(markup);
        self.output.push(Token::jsx_child_brace());
        let inner_tokens = (self.tokenize_nested)(inner);
        let mut nested = JsxParser {
            tokens: inner_tokens,
            index: 0,
            output: Vec::new(),
            limit: 0,
            tokenize_nested: self.tokenize_nested,
        };
        let limit = nested.tokens.len();
        nested.limit = limit;
        nested.run_code(0, limit);
        self.output.append(&mut nested.output);
        self.output.push(Token::jsx_child_brace_close());
        markup.push_str(suffix);
        self.index += 1;
        Some(())
    }

    fn parse_closing_tag(&mut self, markup: &mut String) -> Option<()> {
        self.append_markup(markup, self.index);
        self.index += 1;
        if self.index >= self.limit || self.tokens[self.index].text != "/" {
            return None;
        }
        self.append_markup(markup, self.index);
        self.index += 1;
        while self.index < self.limit && self.tokens[self.index].text != ">" {
            self.append_markup(markup, self.index);
            self.index += 1;
        }
        if self.index >= self.limit {
            return None;
        }
        self.append_markup(markup, self.index);
        self.index += 1;
        self.flush_markup(markup);
        Some(())
    }

    fn append_markup(&mut self, markup: &mut String, index: usize) {
        let token = &self.tokens[index];
        if token.is_newline() {
            self.output.push(Token::newline());
            markup.push(' ');
            return;
        }
        if token.is_whitespace() && token.newline_count() > 0 {
            for _ in 0..token.newline_count() {
                self.output.push(Token::newline());
            }
            markup.push(' ');
            return;
        }
        markup.push_str(&token.text);
    }

    fn flush_markup(&mut self, markup: &mut String) {
        if markup.trim().is_empty() {
            markup.clear();
        } else {
            self.output.push(Token::jsx_markup(std::mem::take(markup)));
        }
    }
}

fn regex_child_parts(text: &str) -> Option<(&str, &str)> {
    let rest = text.strip_prefix("/{")?;
    let mut depth = 1_usize;
    let mut quote = None;
    let mut escaped = false;
    for (index, character) in rest.char_indices() {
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
        if matches!(character, '\'' | '"' | '`') {
            quote = Some(character);
            continue;
        }
        match character {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    let suffix = &rest[index + 1..];
                    return suffix.starts_with('/').then_some((&rest[..index], suffix));
                }
            }
            _ => {}
        }
    }
    None
}

fn brace_close(tokens: &[Token], start: usize, limit: usize) -> Option<usize> {
    let mut depth = 1_usize;
    for (index, token) in tokens.iter().enumerate().take(limit).skip(start) {
        match token.text.as_str() {
            "{" | "${" => depth += 1,
            "}" => {
                depth -= 1;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

fn before_expression(previous: Option<&str>) -> bool {
    previous.is_none_or(|previous| {
        matches!(
            previous,
            "(" | "["
                | "{"
                | "}"
                | ">"
                | ","
                | "="
                | "=>"
                | "return"
                | "?"
                | ":"
                | "&&"
                | "||"
                | "??"
                | "!"
                | "yield"
                | "default"
                | "case"
                | ";"
        )
    })
}

fn is_whitespace(token: &Token) -> bool {
    token.is_whitespace() || token.is_newline()
}

fn is_quoted(token: &Token) -> bool {
    token.is_code() && matches!(token.text.chars().next(), Some('\'' | '"'))
}

fn is_plain_jsx_text(token: &Token) -> bool {
    token.kind == TokenKind::Code
        && token.text.starts_with('<')
        && token.text.contains("</")
        && token.text.ends_with('>')
}

fn is_name_start(token: &Token) -> bool {
    token.is_code()
        && token
            .text
            .chars()
            .next()
            .is_some_and(|character| character.is_alphabetic() || matches!(character, '_' | '$'))
}
