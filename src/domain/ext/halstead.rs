use crate::core::model::{FileInfo, MetricValue, SourceToken};
use crate::domain::ext::{Column, Extension};
use std::collections::BTreeMap;

pub struct Halstead;

impl Extension for Halstead {
    fn name(&self) -> &str {
        "halstead"
    }

    fn needs_tokens(&self) -> bool {
        true
    }

    fn process_file(&self, file: &mut FileInfo) {
        let python = file.language_names.iter().any(|name| name == "python");
        for function in &mut file.function_list {
            let mut operators = BTreeMap::<String, usize>::new();
            let mut operands = BTreeMap::<String, usize>::new();
            for (index, token) in function.tokens.iter().enumerate() {
                let next = function.tokens.get(index + 1);
                match classify(token, next, python) {
                    Class::Operator => *operators.entry(token.text.clone()).or_insert(0) += 1,
                    Class::Operand => *operands.entry(token.text.clone()).or_insert(0) += 1,
                    Class::Skip => {}
                }
            }
            let n1 = operators.len() as f64;
            let n2 = operands.len() as f64;
            let total_n1 = operators.values().sum::<usize>() as f64;
            let total_n2 = operands.values().sum::<usize>() as f64;
            let vocabulary = n1 + n2;
            let length = total_n1 + total_n2;
            let volume = if vocabulary > 0.0 {
                length * vocabulary.log2()
            } else {
                0.0
            };
            let difficulty = if n2 == 0.0 {
                0.0
            } else {
                (n1 / 2.0) * (total_n2 / n2)
            };
            let effort = difficulty * volume;
            function.extra.insert(
                "halstead_volume".to_owned(),
                MetricValue::Float(round_metric(volume)),
            );
            function.extra.insert(
                "halstead_difficulty".to_owned(),
                MetricValue::Float(round_metric(difficulty)),
            );
            function.extra.insert(
                "halstead_effort".to_owned(),
                MetricValue::Float(round_metric(effort)),
            );
        }
    }

    fn columns(&self) -> Vec<Column> {
        vec![
            Column::new("halstead_volume").caption(" H-volume "),
            Column::new("halstead_difficulty").caption(" H-diff "),
            Column::new("halstead_effort").caption(" H-effort "),
        ]
    }
}

fn round_metric(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

#[derive(Clone, Copy)]
enum Class {
    Operator,
    Operand,
    Skip,
}

fn classify(token: &SourceToken, next: Option<&SourceToken>, python: bool) -> Class {
    let text = token.text.as_str();
    if python && is_string_prefix(text) && next.is_some_and(|next| starts_quote(&next.text)) {
        return Class::Skip;
    }
    if python && text == "..." {
        return Class::Operand;
    }
    if text.is_empty() || text.chars().all(char::is_whitespace) {
        return Class::Skip;
    }
    let first = text.chars().next().expect("nonempty token");
    if matches!(first, '"' | '\'') || first.is_ascii_digit() {
        return Class::Operand;
    }
    if first == '.' && text.chars().nth(1).is_some_and(|c| c.is_ascii_digit()) {
        return Class::Operand;
    }
    if first.is_alphabetic() || first == '_' {
        if python {
            if matches!(text, "True" | "False" | "None") {
                return Class::Operand;
            }
            return if is_python_keyword(text) {
                Class::Operator
            } else {
                Class::Operand
            };
        }
        if matches!(
            text,
            "true" | "false" | "null" | "nil" | "none" | "nullptr" | "undefined"
        ) {
            return Class::Operand;
        }
        return if is_keyword_operator(text) {
            Class::Operator
        } else {
            Class::Operand
        };
    }
    Class::Operator
}

fn starts_quote(text: &str) -> bool {
    text.chars().next().is_some_and(|c| matches!(c, '"' | '\''))
}

fn is_string_prefix(text: &str) -> bool {
    matches!(
        text.to_lowercase().as_str(),
        "r" | "u" | "f" | "b" | "fr" | "rf" | "br" | "rb" | "bf" | "fb"
    )
}

fn is_keyword_operator(text: &str) -> bool {
    matches!(
        text,
        "if" | "else"
            | "for"
            | "while"
            | "do"
            | "switch"
            | "case"
            | "default"
            | "break"
            | "continue"
            | "return"
            | "goto"
            | "try"
            | "catch"
            | "finally"
            | "throw"
            | "throws"
            | "int"
            | "long"
            | "short"
            | "char"
            | "float"
            | "double"
            | "void"
            | "bool"
            | "boolean"
            | "unsigned"
            | "signed"
            | "const"
            | "static"
            | "extern"
            | "register"
            | "volatile"
            | "auto"
            | "struct"
            | "union"
            | "enum"
            | "class"
            | "typedef"
            | "public"
            | "private"
            | "protected"
            | "virtual"
            | "inline"
            | "template"
            | "typename"
            | "namespace"
            | "using"
            | "new"
            | "delete"
            | "sizeof"
            | "operator"
            | "import"
            | "package"
            | "extends"
            | "implements"
            | "interface"
            | "synchronized"
            | "function"
            | "var"
            | "let"
            | "typeof"
            | "instanceof"
            | "in"
            | "of"
            | "await"
            | "async"
            | "yield"
            | "and"
            | "or"
            | "not"
            | "xor"
    )
}

fn is_python_keyword(text: &str) -> bool {
    matches!(
        text,
        "and"
            | "as"
            | "assert"
            | "async"
            | "await"
            | "break"
            | "class"
            | "continue"
            | "def"
            | "del"
            | "elif"
            | "else"
            | "except"
            | "finally"
            | "for"
            | "from"
            | "global"
            | "if"
            | "import"
            | "in"
            | "is"
            | "lambda"
            | "nonlocal"
            | "not"
            | "or"
            | "pass"
            | "raise"
            | "return"
            | "try"
            | "while"
            | "with"
            | "yield"
    )
}
