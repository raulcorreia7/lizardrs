use crate::domain::context::AnalysisContext;
use crate::domain::ext::Extension;

pub struct NonStrict;

impl Extension for NonStrict {
    fn name(&self) -> &str {
        "nonstrict"
    }

    fn start_file(&self, context: &mut AnalysisContext) {
        for operator in [
            "&&", "||", "and", "or", "not", "!", "andalso", "orelse", "xor", ".and.",
            ".or.", "AND", "OR", "&", "|", "??", "??=",
        ] {
            context.conditions.remove(operator);
        }
    }
}
