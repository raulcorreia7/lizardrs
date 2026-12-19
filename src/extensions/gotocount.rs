use crate::analysis::AnalysisContext;
use crate::extension::{Column, Extension};
use crate::model::MetricValue;
use crate::token::Token;

pub struct GotoCount;

impl Extension for GotoCount {
    fn name(&self) -> &str {
        "gotocount"
    }

    fn process_token(&self, token: Token, context: &mut AnalysisContext) -> Option<Token> {
        let count = context
            .current_function
            .extra
            .entry("goto_count".to_owned())
            .or_insert(MetricValue::Integer(0));
        if token.text == "goto" {
            if let MetricValue::Integer(value) = count {
                *value += 1;
            }
        }
        Some(token)
    }

    fn columns(&self) -> Vec<Column> {
        vec![Column::new("goto_count")
            .caption(" goto's ")
            .default(MetricValue::Integer(0))]
    }
}
