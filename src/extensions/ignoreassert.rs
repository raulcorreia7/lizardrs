use crate::analysis::AnalysisContext;
use crate::extension::Extension;
use crate::token::Token;

pub struct IgnoreAssert;

impl Extension for IgnoreAssert {
    fn name(&self) -> &str {
        "ignoreassert"
    }

    fn start_file(&self, context: &mut AnalysisContext) {
        context
            .extension_counters
            .insert("ignoreassert.active".to_owned(), 0);
        context
            .extension_counters
            .insert("ignoreassert.depth".to_owned(), 0);
    }

    fn process_token(&self, mut token: Token, context: &mut AnalysisContext) -> Option<Token> {
        let active = context
            .extension_counters
            .get("ignoreassert.active")
            .copied()
            .unwrap_or(0);
        if active == 1 {
            let mut decrement = false;
            let mut finished = false;
            {
                let depth = context
                    .extension_counters
                    .entry("ignoreassert.depth".to_owned())
                    .or_insert(0);
                match token.text.as_str() {
                    "(" => *depth += 1,
                    ")" => *depth -= 1,
                    _ => {}
                }
                if matches!(token.text.as_str(), "&&" | "||" | "?" | "??")
                    && context.conditions.contains(&token.text)
                    && !token.optional
                {
                    decrement = true;
                    if token.text == "&&" {
                        token = token.with_ignored_condition();
                    }
                }
                finished = *depth == 0;
            }
            if decrement {
                context.add_condition(-1);
            }
            if finished {
                context
                    .extension_counters
                    .insert("ignoreassert.active".to_owned(), 0);
            }
            return Some(token);
        }
        if matches!(token.text.as_str(), "assert" | "static_assert") {
            context
                .extension_counters
                .insert("ignoreassert.active".to_owned(), 1);
            context
                .extension_counters
                .insert("ignoreassert.depth".to_owned(), 0);
        }
        Some(token)
    }
}
