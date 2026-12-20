use super::tables::{ends_expression, starts_statement};
use crate::token::Token;

const HEADED: &[&str] = &["if", "for", "while", "switch", "catch"];
const UNHEADED: &[&str] = &["else", "do", "try", "finally"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Open(char),
    Head,
}

pub struct StatementEnds {
    line: i64,
    previous: String,
    groups: Vec<Group>,
    head: bool,
    body: bool,
}

impl StatementEnds {
    pub fn new() -> Self {
        Self {
            line: 1,
            previous: "{".to_owned(),
            groups: Vec::new(),
            head: false,
            body: false,
        }
    }

    pub fn ends_before(&mut self, token: &Token, start_line: i64, end_line: i64) -> bool {
        let text = token.text.as_str();
        let ends = (text == "}" || start_line != self.line)
            && !self.body
            && self.previous != "}"
            && (self.groups.is_empty()
                || self.groups.last() == Some(&Group::Open('{')))
            && ends_expression(&self.previous)
            && starts_statement(text);
        self.read(token);
        self.previous = text.to_owned();
        self.line = end_line;
        ends
    }

    fn read(&mut self, token: &Token) {
        let text = token.text.as_str();
        self.body = false;
        if token.member_name {
            self.head = false;
            return;
        }
        if matches!(text, "(" | "[" | "?[" | "{") {
            self.groups.push(if self.head && text == "(" {
                Group::Head
            } else {
                Group::Open(text.chars().next_back().expect("nonempty token"))
            });
        } else if matches!(text, ")" | "]" | "}") {
            self.body = self.groups.pop() == Some(Group::Head);
        } else if UNHEADED.contains(&text) {
            self.body = true;
        }
        self.head = HEADED.contains(&text);
    }
}
