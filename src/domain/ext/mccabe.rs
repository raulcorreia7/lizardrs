use crate::domain::context::AnalysisContext;
use crate::domain::ext::Extension;
use crate::lex::Token;

pub struct McCabe;

impl Extension for McCabe {
    fn name(&self) -> &str {
        "mccabe"
    }

    fn process_token(&self, token: Token, context: &mut AnalysisContext) -> Option<Token> {
        let mut decrement = false;
        {
            let state = context
                .extension_counters
                .entry("mccabe.state".to_owned())
                .or_insert(0);
            match *state {
                0 => {
                    if token.text == "case" {
                        *state = 1;
                    }
                }
                1 => {
                    if token.text == ":" {
                        *state = 2;
                    }
                }
                _ => {
                    if token.text == "case" {
                        decrement = true;
                        *state = 1;
                    } else {
                        *state = 0;
                    }
                }
            }
        }
        if decrement {
            context.add_condition(-1);
            context.add_nd_condition(-1);
        }
        Some(token)
    }
}
