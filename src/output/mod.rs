use crate::extension::Extension;
use crate::model::{FileInformation, FunctionInfo};
use std::sync::Arc;
use std::collections::BTreeMap;
use std::fmt::Write as _;

pub mod html;
pub mod modern;
pub mod structured;
pub mod text;

#[derive(Clone, Debug)]
pub struct OutputItem {
    pub value: String,
    pub caption: Option<String>,
    pub average_caption: Option<String>,
}

#[derive(Clone, Debug)]
pub struct OutputScheme {
    pub items: Vec<OutputItem>,
}

impl OutputScheme {
    pub fn new() -> Self {
        Self {
            items: vec![
                OutputItem {
                    value: "nloc".to_owned(),
                    caption: Some("  NLOC  ".to_owned()),
                    average_caption: Some(" Avg.NLOC ".to_owned()),
                },
                OutputItem {
                    value: "cyclomatic_complexity".to_owned(),
                    caption: Some("  CCN  ".to_owned()),
                    average_caption: Some(" AvgCCN ".to_owned()),
                },
                OutputItem {
                    value: "token_count".to_owned(),
                    caption: Some(" token ".to_owned()),
                    average_caption: Some(" Avg.token ".to_owned()),
                },
                OutputItem {
                    value: "parameter_count".to_owned(),
                    caption: Some(" PARAM ".to_owned()),
                    average_caption: None,
                },
                OutputItem {
                    value: "length".to_owned(),
                    caption: Some(" length ".to_owned()),
                    average_caption: None,
                },
                OutputItem {
                    value: "location".to_owned(),
                    caption: Some(" location  ".to_owned()),
                    average_caption: None,
                },
            ],
        }
    }

    pub fn for_extensions(extensions: &[Arc<dyn Extension>]) -> Self {
        let mut scheme = Self::new();
        let location = scheme.items.pop().expect("core location column");
        for extension in extensions {
            for column in extension.columns() {
                scheme.items.push(OutputItem {
                    value: column.name,
                    caption: column.caption,
                    average_caption: column.average_caption,
                });
            }
        }
        scheme.items.push(location);
        scheme
    }

    pub fn captions(&self) -> String {
        self.items
            .iter()
            .filter_map(|item| item.caption.as_deref())
            .collect()
    }

    pub fn function_info_head(&self) -> String {
        let captions = self.captions();
        format!(
            "{}\n{}\n{}",
            "=".repeat(captions.len()),
            captions,
            "-".repeat(captions.len())
        )
    }

    pub fn function_info(&self, function: &FunctionInfo) -> String {
        let mut output = String::new();
        for item in &self.items {
            let Some(caption) = &item.caption else {
                continue;
            };
            let value = function
                .metric(&item.value)
                .map(|value| value.to_string())
                .unwrap_or_else(|| "None".to_owned());
            write!(output, "{value:>width$}", width = caption.len())
                .expect("string write");
        }
        output
    }

    pub fn average_captions(&self) -> String {
        self.items
            .iter()
            .filter_map(|item| item.average_caption.as_deref())
            .collect()
    }

    pub fn average_values(&self, file: &FileInformation) -> String {
        let mut output = String::new();
        for item in &self.items {
            let Some(caption) = &item.average_caption else {
                continue;
            };
            let value = file.functions_average(&item.value);
            write!(output, "{value:>width$.1}", width = caption.len())
                .expect("string write");
        }
        output
    }

    pub fn extension_items(&self) -> &[OutputItem] {
        let end = self.items.len().saturating_sub(1);
        &self.items[5..end]
    }

    pub fn value_columns(&self) -> Vec<String> {
        self.items.iter().map(|item| item.value.clone()).collect()
    }
}

impl Default for OutputScheme {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Debug)]
pub struct ReportOptions {
    pub verbose: bool,
    pub compact: bool,
    pub thresholds: BTreeMap<String, i64>,
    pub sorting: Vec<String>,
    pub whitelist: String,
    pub warnings_to_stderr: bool,
    pub generated_at: String,
}

impl Default for ReportOptions {
    fn default() -> Self {
        Self {
            verbose: false,
            compact: false,
            thresholds: BTreeMap::new(),
            sorting: Vec::new(),
            whitelist: "whitelizard.txt".to_owned(),
            warnings_to_stderr: false,
            generated_at: String::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct RenderedReport {
    pub output: String,
    pub warning_output: String,
    pub warning_count: usize,
}

impl RenderedReport {
    pub fn new(output: String, warning_count: usize) -> Self {
        Self {
            output,
            warning_output: String::new(),
            warning_count,
        }
    }
}
