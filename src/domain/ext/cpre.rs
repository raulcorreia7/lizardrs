use crate::domain::context::AnalysisContext;
use crate::domain::ext::Extension;
use crate::lex::Token;

pub struct CPre;

impl Extension for CPre {
    fn name(&self) -> &str {
        "cpre"
    }

    fn ordering_index(&self) -> usize {
        0
    }

    fn preprocess_tokens(&self, tokens: Vec<Token>, context: &mut AnalysisContext) -> Vec<Token> {
        if !context
            .language_names
            .iter()
            .any(|name| matches!(name.as_str(), "c" | "cpp"))
        {
            return tokens;
        }
        let mut result = Vec::new();
        let mut else_count = 0_usize;
        let mut if_stack = Vec::<String>::new();
        for token in tokens {
            if token.text.starts_with('#') {
                if_stack.push(token.text.clone());
                else_count += token.text.matches("#else").count();
                if token.text.starts_with("#endif") {
                    while let Some(last) = if_stack.pop() {
                        else_count = else_count.saturating_sub(last.matches("#else").count());
                        if last.starts_with("#if") {
                            break;
                        }
                    }
                }
                for _ in 0..token.text.matches('\n').count() {
                    result.push(Token::newline());
                }
            } else if else_count > 0 {
                for _ in 0..token.text.matches('\n').count() {
                    result.push(Token::newline());
                }
            } else if !(if_stack
                .last()
                .is_some_and(|last| last.starts_with("#elif")))
            {
                result.push(token);
            }
        }
        result
    }
}
