use crate::domain::context::AnalysisContext;
use crate::domain::ext::Extension;
use crate::lex::Token;

pub struct ComplexTags;

impl Extension for ComplexTags {
    fn name(&self) -> &str {
        "complextags"
    }

    fn process_token(&self, token: Token, context: &mut AnalysisContext) -> Option<Token> {
        if context.current_function.complex_tags.is_none() {
            context.current_function.complex_tags = Some(Vec::new());
        }
        if context.conditions.contains(&token.text)
            && !token.member_name
            && !token.optional
            && let Some(tags) = &mut context.current_function.complex_tags
        {
            tags.push((token.text.clone(), context.current_line));
        }
        Some(token)
    }
}
