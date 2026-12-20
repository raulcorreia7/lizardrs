use crate::core::model::{FileInfo, MetricValue};
use crate::domain::context::AnalysisContext;
use crate::lex::Token;
use std::fmt::Write as _;
use std::path::PathBuf;

const DEFAULT_EXTENSION_ORDER: usize = 100;

#[derive(Clone, Debug)]
pub struct Column {
    pub name: String,
    pub caption: Option<String>,
    pub average_caption: Option<String>,
    pub default: Option<MetricValue>,
}

impl Column {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            caption: None,
            average_caption: None,
            default: None,
        }
    }

    pub fn caption(mut self, caption: impl Into<String>) -> Self {
        self.caption = Some(caption.into());
        self
    }

    pub fn average_caption(mut self, caption: impl Into<String>) -> Self {
        self.average_caption = Some(caption.into());
        self
    }

    pub fn default(mut self, value: MetricValue) -> Self {
        self.default = Some(value);
        self
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CodeSnippet {
    pub file_name: String,
    pub start_line: i64,
    pub end_line: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DuplicateReport {
    pub blocks: Vec<Vec<CodeSnippet>>,
    pub duplicate_rate: f64,
    pub unique_rate: f64,
}

impl DuplicateReport {
    pub fn format_text(&self) -> String {
        let mut out = String::new();
        out.push_str("Duplicates\n===================================\n");
        for block in &self.blocks {
            out.push_str("Duplicate block:\n--------------------------\n");
            for snippet in block {
                let _ = writeln!(
                    out,
                    "{}:{} ~ {}",
                    snippet.file_name, snippet.start_line, snippet.end_line
                );
            }
            out.push_str("^^^^^^^^^^^^^^^^^^^^^^^^^^\n\n");
        }
        let _ = writeln!(
            out,
            "Total duplicate rate: {:.2}%",
            self.duplicate_rate * 100.0
        );
        let _ = writeln!(out, "Total unique rate: {:.2}%", self.unique_rate * 100.0);
        out
    }
}

/// Pure, deterministic side-channel artifact returned by an extension instead of performing
/// direct stdout printing or filesystem writes inside analysis workers.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq)]
pub enum ExtensionArtifact {
    StdoutText {
        extension: String,
        content: String,
    },
    Duplicate(DuplicateReport),
    FileOutput {
        extension: String,
        path: PathBuf,
        content: String,
    },
}

impl ExtensionArtifact {
    pub fn format_stdout(&self) -> Option<String> {
        match self {
            Self::StdoutText { content, .. } => Some(content.clone()),
            Self::Duplicate(report) => Some(report.format_text()),
            Self::FileOutput { .. } => None,
        }
    }
}

/// Stateless, thread-safe extension contract (`Send + Sync`, zero cross-run mutable state).
pub trait Extension: Send + Sync {
    fn name(&self) -> &str;

    fn ordering_index(&self) -> usize {
        DEFAULT_EXTENSION_ORDER
    }

    fn start_file(&self, _context: &mut AnalysisContext) {}

    fn preprocess_tokens(&self, tokens: Vec<Token>, _context: &mut AnalysisContext) -> Vec<Token> {
        tokens
    }

    fn needs_tokens(&self) -> bool {
        false
    }

    /// Returns `true` only if this extension produces a distinct pre-aggregation row snapshot
    /// for text rendering (currently only `duplicated_param_list`).
    fn separates_text_rows(&self) -> bool {
        false
    }

    fn process_token(&self, token: Token, _context: &mut AnalysisContext) -> Option<Token> {
        Some(token)
    }

    fn process_file(&self, _file: &mut FileInfo) {}

    fn end_file(&self, _context: &mut AnalysisContext) {}

    fn cross_file(&self, _files: &mut Vec<FileInfo>) -> Option<ExtensionArtifact> {
        None
    }

    fn cross_file_rows(
        &self,
        files: &mut Vec<FileInfo>,
    ) -> (Option<Vec<FileInfo>>, Option<ExtensionArtifact>) {
        let artifact = self.cross_file(files);
        (None, artifact)
    }

    fn columns(&self) -> Vec<Column> {
        Vec::new()
    }

    fn silent_all_others(&self) -> bool {
        false
    }
}
