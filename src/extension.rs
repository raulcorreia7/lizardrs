use crate::analysis::AnalysisContext;
use crate::model::{FileInformation, MetricValue};
use crate::token::Token;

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

pub trait Extension: Send + Sync {
    fn name(&self) -> &str;

    fn ordering_index(&self) -> usize {
        100
    }

    fn start_file(&self, _context: &mut AnalysisContext) {}

    fn preprocess_tokens(&self, tokens: Vec<Token>, _context: &mut AnalysisContext) -> Vec<Token> {
        tokens
    }

    fn needs_tokens(&self) -> bool {
        false
    }

    fn process_token(&self, token: Token, _context: &mut AnalysisContext) -> Option<Token> {
        Some(token)
    }

    fn process_file(&self, _file: &mut FileInformation) {}

    fn end_file(&self, _context: &mut AnalysisContext) {}

    fn cross_file(&self, _files: &mut Vec<FileInformation>) {}

    fn cross_file_rows(&self, files: &mut Vec<FileInformation>) -> Vec<FileInformation> {
        self.cross_file(files);
        files.clone()
    }

    fn columns(&self) -> Vec<Column> {
        Vec::new()
    }

    fn silent_all_others(&self) -> bool {
        false
    }

    fn print_result(&self) {}
}
