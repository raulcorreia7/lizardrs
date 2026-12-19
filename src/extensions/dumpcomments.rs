use crate::analysis::AnalysisContext;
use crate::extension::Extension;
use crate::token::Token;

pub struct DumpComments;

impl Extension for DumpComments {
    fn name(&self) -> &str {
        "dumpcomments"
    }

    fn ordering_index(&self) -> usize {
        1
    }

    fn start_file(&self, context: &mut AnalysisContext) {
        println!("====================");
        println!("{}", context.fileinfo.filename);
        println!("--------------------");
        context
            .extension_counters
            .insert("dumpcomments.first".to_owned(), 1);
    }

    fn process_token(&self, token: Token, context: &mut AnalysisContext) -> Option<Token> {
        if token.is_comment() {
            let body = token
                .text
                .strip_prefix("//")
                .or_else(|| token.text.strip_prefix("/*"))
                .or_else(|| token.text.strip_prefix('#'))
                .unwrap_or(&token.text);
            let first = context
                .extension_counters
                .get("dumpcomments.first")
                .copied()
                .unwrap_or(1);
            if first == 0 || !body.to_lowercase().contains("copyright") {
                println!("{body}");
            }
            context
                .extension_counters
                .insert("dumpcomments.first".to_owned(), 0);
        }
        Some(token)
    }

    fn silent_all_others(&self) -> bool {
        true
    }
}
