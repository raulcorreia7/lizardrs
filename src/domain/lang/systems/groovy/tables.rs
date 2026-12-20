use crate::lex::Token;

const TABLE_TOKENS: &[&str] = &["\n", "{", "(", "[", "?[", "}", ")", "]", ":"];
const INFIX_WORDS: &[&str] = &["in", "instanceof", "as"];

pub fn preprocess(tokens: Vec<Token>) -> Vec<Token> {
    DataTables::new().run(tokens)
}

struct DataTables {
    brackets: Vec<char>,
    where_depth: Option<usize>,
    row: bool,
    line_ends: bool,
    recent: (String, String),
    line: Vec<Token>,
    columns: Vec<usize>,
    statements: i64,
    in_statement: bool,
}

impl DataTables {
    fn new() -> Self {
        Self {
            brackets: Vec::new(),
            where_depth: None,
            row: false,
            line_ends: true,
            recent: ("\n".to_owned(), "\n".to_owned()),
            line: Vec::new(),
            columns: Vec::new(),
            statements: 0,
            in_statement: false,
        }
    }

    fn run(mut self, tokens: Vec<Token>) -> Vec<Token> {
        let mut output = Vec::with_capacity(tokens.len());
        for token in tokens {
            if token.is_whitespace() && token.text != "\n" {
                continue;
            }
            if self.where_depth.is_none() && self.line.is_empty() {
                if TABLE_TOKENS.contains(&token.text.as_str()) {
                    self.outside_tables(&token);
                }
                if !is_comment(&token) {
                    self.recent = (self.recent.1.clone(), token.text.clone());
                }
                output.push(token);
                continue;
            }

            self.line_ends = false;
            self.read(&token, self.line.len());
            if !is_comment(&token) && (token.text != "\n" || self.line_ends) {
                self.recent = (self.recent.1.clone(), token.text.clone());
            }
            self.line.push(token);
            if self.line_ends || self.where_depth.is_none() {
                self.end_line(&mut output);
            }
        }
        output
    }

    fn outside_tables(&mut self, token: &Token) {
        let text = token.text.as_str();
        if matches!(text, "{" | "(" | "[" | "?[") {
            self.brackets
                .push(text.chars().next_back().expect("nonempty token"));
        } else if matches!(text, "}" | ")" | "]") {
            self.brackets.pop();
        } else if text == ":"
            && self.recent.1 == "where"
            && self.recent.0 == "\n"
            && self.brackets.last() == Some(&'{')
        {
            self.label("where");
        }
    }

    fn end_line(&mut self, output: &mut Vec<Token>) {
        if self.statements + i64::from(self.in_statement) < 2 {
            for index in self.columns.drain(..) {
                if let Some(token) = self.line.get_mut(index) {
                    let space_before = token.space_before;
                    *token = Token::new("|");
                    token.space_before = space_before;
                }
            }
        }
        output.append(&mut self.line);
        self.columns.clear();
        self.statements = 0;
        self.in_statement = false;
    }

    fn read(&mut self, token: &Token, index: usize) {
        let text = token.text.as_str();
        if text == "\n" || (text.starts_with("/*") && text.contains('\n')) {
            self.new_line();
            return;
        }
        if is_comment(token) {
            return;
        }
        if matches!(text, "{" | "(" | "[" | "?[") {
            self.brackets
                .push(text.chars().next_back().expect("nonempty token"));
        } else if matches!(text, "}" | ")" | "]") {
            self.brackets.pop();
            if self
                .where_depth
                .is_some_and(|depth| self.brackets.len() < depth)
            {
                self.where_depth = None;
                return;
            }
        } else if text == ":"
            && self.recent.0 == "\n"
            && self.brackets.last() == Some(&'{')
            && self
                .where_depth
                .is_none_or(|depth| depth == self.brackets.len())
        {
            self.label(&self.recent.1.clone());
            return;
        } else if self.where_depth == Some(self.brackets.len()) {
            self.row_token(token, index);
            return;
        }
        self.in_statement = true;
    }

    fn new_line(&mut self) {
        let previous = self.recent.1.as_str();
        if matches!(previous, "\n" | ":" | ";" | "{" | "}") || ends_expression(previous) {
            self.row = true;
            self.line_ends = true;
        }
    }

    fn row_token(&mut self, token: &Token, index: usize) {
        if token.in_string {
            return;
        }
        let text = token.text.as_str();
        if text == ";" {
            self.statements += i64::from(self.in_statement);
            self.in_statement = false;
            return;
        }
        self.in_statement = true;
        if matches!(text, "=" | "<<") || (matches!(text, "||" | "&&") && self.recent.1 == "\n") {
            self.row = false;
        } else if text == "||" && self.row {
            self.columns.push(index);
        }
    }

    fn label(&mut self, label: &str) {
        if label == "where" {
            self.where_depth = Some(self.brackets.len());
            self.row = true;
        } else if label == "filter" {
            self.where_depth = None;
        }
    }
}

fn is_comment(token: &Token) -> bool {
    token.text.starts_with("//") || token.text.starts_with("/*")
}

pub(crate) fn is_word(text: &str) -> bool {
    text.chars()
        .next()
        .is_some_and(|character| character.is_alphabetic() || matches!(character, '_' | '$'))
}

pub(crate) fn ends_expression(text: &str) -> bool {
    let Some(first) = text.chars().next() else {
        return false;
    };
    if is_word(text) || first.is_ascii_digit() || matches!(first, '\'' | '"') {
        return !INFIX_WORDS.contains(&text) && text != "new";
    }
    matches!(text, ")" | "]" | "}" | "++" | "--")
}

pub(crate) fn starts_statement(text: &str) -> bool {
    let Some(first) = text.chars().next() else {
        return false;
    };
    if is_word(text) || first.is_ascii_digit() || matches!(first, '\'' | '"') {
        return !INFIX_WORDS.contains(&text);
    }
    matches!(text, "@" | "{" | "}" | "(" | "[" | "!" | "++" | "--")
}
