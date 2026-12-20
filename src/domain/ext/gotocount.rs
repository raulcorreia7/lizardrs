use crate::core::model::MetricValue;
use crate::domain::context::AnalysisContext;
use crate::domain::ext::{Column, Extension};
use crate::lex::Token;

pub struct GotoCount;

impl Extension for GotoCount {
    fn name(&self) -> &str {
        "gotocount"
    }

    fn process_token(&self, token: Token, context: &mut AnalysisContext) -> Option<Token> {
        let count = context
            .current_function
            .extra
            .entry_or_insert("goto_count", MetricValue::Integer(0));
        if token.text == "goto"
            && let MetricValue::Integer(value) = count
        {
            *value += 1;
        }
        Some(token)
    }

    fn columns(&self) -> Vec<Column> {
        vec![
            Column::new("goto_count")
                .caption(" goto's ")
                .default(MetricValue::Integer(0)),
        ]
    }
}
