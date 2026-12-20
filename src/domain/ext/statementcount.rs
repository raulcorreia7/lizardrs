use crate::core::model::MetricValue;
use crate::domain::context::AnalysisContext;
use crate::domain::ext::{Column, Extension};
use crate::lex::Token;

pub struct StatementCount;

impl Extension for StatementCount {
    fn name(&self) -> &str {
        "statementcount"
    }

    fn start_file(&self, context: &mut AnalysisContext) {
        let c_family = context
            .language_names
            .iter()
            .any(|name| name == "c" || name == "cpp");
        if c_family {
            context
                .current_function
                .extra
                .insert("statement_count".to_owned(), MetricValue::Integer(0));
        }
        context
            .extension_counters
            .insert("statementcount.block_count".to_owned(), 0);
    }

    fn process_token(&self, token: Token, context: &mut AnalysisContext) -> Option<Token> {
        let c_family = context
            .language_names
            .iter()
            .any(|name| name == "c" || name == "cpp");
        if !c_family {
            context
                .current_function
                .extra
                .insert("statement_count".to_owned(), MetricValue::None);
            return Some(token);
        }

        let text = token.text.as_str();
        let mut increment = i64::from(matches!(
            text,
            ";" | "if" | "for" | "while" | ":" | "switch"
        ));
        let block_count = context
            .extension_counters
            .entry("statementcount.block_count".to_owned())
            .or_insert(0);
        if text == "{" {
            if *block_count != 0 {
                increment += 1;
            }
            *block_count += 1;
        } else if text == "}" && *block_count > 0 {
            *block_count -= 1;
        }

        let count = context
            .current_function
            .extra
            .entry_or_insert("statement_count", MetricValue::Integer(0));
        if let MetricValue::Integer(value) = count {
            *value += increment;
        }
        Some(token)
    }

    fn columns(&self) -> Vec<Column> {
        vec![
            Column::new("statement_count")
                .caption("statements")
                .default(MetricValue::None),
        ]
    }
}
