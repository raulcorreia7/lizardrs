use crate::core::model::{FileInfo, MetricValue};
use crate::domain::context::AnalysisContext;
use crate::domain::ext::{Extension, ExtensionArtifact};
use crate::lex::Token;
use std::fmt::Write as _;

const DUMP_KEY: &str = "__dumpcomments.output";

pub struct DumpComments;

impl Extension for DumpComments {
    fn name(&self) -> &str {
        "dumpcomments"
    }

    fn ordering_index(&self) -> usize {
        1
    }

    fn start_file(&self, context: &mut AnalysisContext) {
        let header = format!(
            "====================\n{}\n--------------------\n",
            context.fileinfo.filename
        );
        context
            .extension_text
            .insert(DUMP_KEY.to_owned(), header);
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
                if let Some(buf) = context.extension_text.get_mut(DUMP_KEY) {
                    let _ = writeln!(buf, "{body}");
                }
            }
            context
                .extension_counters
                .insert("dumpcomments.first".to_owned(), 0);
        }
        Some(token)
    }

    fn end_file(&self, context: &mut AnalysisContext) {
        if let Some(buf) = context.extension_text.remove(DUMP_KEY) {
            context
                .fileinfo
                .extra
                .insert(DUMP_KEY.to_owned(), MetricValue::Text(buf));
        }
    }

    fn cross_file(&self, files: &mut Vec<FileInfo>) -> Option<ExtensionArtifact> {
        let mut combined = String::new();
        for file in files.iter() {
            if let Some(MetricValue::Text(chunk)) = file.extra.get(DUMP_KEY) {
                combined.push_str(chunk);
            }
        }
        Some(ExtensionArtifact::StdoutText {
            extension: "dumpcomments".to_owned(),
            content: combined,
        })
    }

    fn silent_all_others(&self) -> bool {
        true
    }
}
