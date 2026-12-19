use crate::analysis::AnalysisContext;
use crate::extension::Extension;

pub struct Outside;

impl Extension for Outside {
    fn name(&self) -> &str {
        "outside"
    }

    fn end_file(&self, context: &mut AnalysisContext) {
        context.end_of_function();
    }
}
