use crate::core::model::{FileInfo, FunctionInfo, MetricValue};
use std::collections::BTreeMap;
use std::fmt::Write as _;

const INITIAL_FN_ROW_CAP: usize = 96;
const INITIAL_AVG_ROW_CAP: usize = 48;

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

    pub fn captions(&self) -> String {
        let mut out = String::new();
        for item in &self.items {
            if let Some(caption) = &item.caption {
                out.push_str(caption);
            }
        }
        out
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

    pub fn write_function_info(&self, output: &mut String, function: &FunctionInfo) {
        for item in &self.items {
            let Some(caption) = &item.caption else {
                continue;
            };
            let width = caption.len();
            match item.value.as_str() {
                "nloc" => write!(output, "{:>width$}", function.nloc).expect("string write"),
                "cyclomatic_complexity" => {
                    write!(output, "{:>width$}", function.cyclomatic_complexity)
                        .expect("string write")
                }
                "token_count" => {
                    write!(output, "{:>width$}", function.token_count).expect("string write")
                }
                "parameter_count" => {
                    write!(output, "{:>width$}", function.parameter_count()).expect("string write")
                }
                "length" => write!(output, "{:>width$}", function.length()).expect("string write"),
                "location" => write!(
                    output,
                    " {}@{}-{}@{}",
                    function.name, function.start_line, function.end_line, function.filename
                )
                .expect("string write"),
                other => {
                    let value = function
                        .metric(other)
                        .map(|v| format_metric_value(&v))
                        .unwrap_or_else(|| "None".to_owned());
                    write!(output, "{value:>width$}").expect("string write");
                }
            }
        }
    }

    pub fn function_info(&self, function: &FunctionInfo) -> String {
        let mut output = String::with_capacity(INITIAL_FN_ROW_CAP);
        self.write_function_info(&mut output, function);
        output
    }

    pub fn average_captions(&self) -> String {
        let mut out = String::new();
        for item in &self.items {
            if let Some(caption) = &item.average_caption {
                out.push_str(caption);
            }
        }
        out
    }

    pub fn write_average_values(&self, output: &mut String, file: &FileInfo) {
        for item in &self.items {
            let Some(caption) = &item.average_caption else {
                continue;
            };
            let value = file.functions_average(&item.value);
            write!(output, "{value:>width$.1}", width = caption.len()).expect("string write");
        }
    }

    pub fn write_aggregate_averages(&self, output: &mut String, files: &[FileInfo]) {
        let total_fns: usize = files.iter().map(|f| f.function_list.len()).sum();
        for item in &self.items {
            let Some(caption) = &item.average_caption else {
                continue;
            };
            let value = if total_fns == 0 {
                0.0
            } else {
                let sum: f64 = files
                    .iter()
                    .flat_map(|f| &f.function_list)
                    .filter_map(|func| func.metric_f64(&item.value))
                    .sum();
                sum / total_fns as f64
            };
            write!(output, "{value:>width$.1}", width = caption.len()).expect("string write");
        }
    }

    pub fn average_values(&self, file: &FileInfo) -> String {
        let mut output = String::with_capacity(INITIAL_AVG_ROW_CAP);
        self.write_average_values(&mut output, file);
        output
    }

    pub fn extension_items(&self) -> &[OutputItem] {
        const CORE_LEADING_COLUMNS: usize = 5;
        let end = self.items.len().saturating_sub(1);
        &self.items[CORE_LEADING_COLUMNS..end]
    }

    pub fn value_columns(&self) -> Vec<String> {
        self.items.iter().map(|item| item.value.clone()).collect()
    }
}

fn format_metric_value(value: &MetricValue) -> String {
    value.to_string()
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
