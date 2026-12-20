use crate::domain::context::AnalysisContext;
use crate::domain::ext::{Column, Extension};
use crate::core::model::MetricValue;
use crate::lex::Token;

pub struct ExitCount;

impl Extension for ExitCount {
    fn name(&self) -> &str {
        "exitcount"
    }

    fn process_token(&self, token: Token, context: &mut AnalysisContext) -> Option<Token> {
        if !context.current_function.extra.contains_key("exit_count") {
            context
                .current_function
                .extra
                .insert("exit_count".to_owned(), MetricValue::Integer(1));
            context
                .extension_counters
                .insert("exitcount.first_return".to_owned(), 1);
        }
        if token.text == "return" && !token.member_name {
            let first = context
                .extension_counters
                .get("exitcount.first_return")
                .copied()
                .unwrap_or(0);
            if first == 1 {
                context
                    .extension_counters
                    .insert("exitcount.first_return".to_owned(), 0);
            } else if let Some(MetricValue::Integer(count)) = context
                .current_function
                .extra
                .get_mut("exit_count")
            {
                *count += 1;
            }
        }
        Some(token)
    }

    fn columns(&self) -> Vec<Column> {
        vec![Column::new("exit_count")
            .caption("exits")
            .default(MetricValue::Integer(1))]
    }
}
