use super::{OutputScheme, RenderedReport, ReportOptions};
use crate::model::{AllResult, FileInformation, FunctionInfo};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;

pub fn render(
    files: &[FileInformation],
    options: &ReportOptions,
    scheme: &OutputScheme,
) -> RenderedReport {
    render_with_rows(files, files, options, scheme)
}

pub fn render_with_rows(
    files: &[FileInformation],
    row_files: &[FileInformation],
    options: &ReportOptions,
    scheme: &OutputScheme,
) -> RenderedReport {
    let whitelist = Whitelist::load(&options.whitelist);
    let is_warning = |function: &FunctionInfo| {
        exceeds_thresholds(function, &options.thresholds) && !whitelist.matches(function)
    };
    let mut output = String::new();
    writeln!(output, "{}", scheme.function_info_head()).expect("string write");
    for file in row_files {
        for function in &file.function_list {
            if options.compact && is_trivial_nested_callback(function) && !is_warning(function) {
                continue;
            }
            writeln!(output, "{}", scheme.function_info(function)).expect("string write");
        }
    }
    writeln!(output, "{} file analyzed.", files.len()).expect("string write");
    writeln!(output, "==============================================================")
        .expect("string write");
    writeln!(
        output,
        "NLOC   {} function_cnt    file",
        scheme.average_captions()
    )
    .expect("string write");
    writeln!(output, "--------------------------------------------------------------")
        .expect("string write");
    for file in files {
        writeln!(
            output,
            "{:7}{}{:10}     {}",
            file.nloc,
            scheme.average_values(file),
            file.function_list.len(),
            file.filename
        )
        .expect("string write");
    }

    let warnings = warning_functions(files, options, &whitelist);
    let warning_count = warnings.len();
    let warning_nloc: i64 = warnings.iter().map(|function| function.nloc).sum();
    let mut warning_output = String::new();
    if warnings.is_empty() {
        write_warnings(&mut output, &warnings, options, scheme);
    } else if options.warnings_to_stderr {
        write_warnings(&mut warning_output, &warnings, options, scheme);
    } else {
        write_warnings(&mut output, &warnings, options, scheme);
    }
    write_total(&mut output, warning_count, warning_nloc, files, scheme);
    RenderedReport {
        output,
        warning_output,
        warning_count,
    }
}

pub fn count_warnings(files: &[FileInformation], options: &ReportOptions) -> usize {
    let whitelist = Whitelist::load(&options.whitelist);
    warning_functions(files, options, &whitelist).len()
}

pub fn render_warnings(
    files: &[FileInformation],
    options: &ReportOptions,
    scheme: &OutputScheme,
    msvs: bool,
) -> RenderedReport {
    let whitelist = Whitelist::load(&options.whitelist);
    let warnings = warning_functions(files, options, &whitelist);
    let mut output = String::new();
    for function in &warnings {
        if msvs {
            let metrics = scheme
                .items
                .iter()
                .take(scheme.items.len().saturating_sub(1))
                .map(|item| {
                    let value = function
                        .metric(&item.value)
                        .map(|value| value.to_string())
                        .unwrap_or_else(|| "None".to_owned());
                    format!(
                        "{value} {}",
                        item.caption.as_deref().unwrap_or_default().trim()
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            writeln!(
                output,
                "{}({}): warning: {} ({}) has {metrics}",
                function.filename, function.start_line, function.name, function.long_name
            )
            .expect("string write");
        } else {
            let nesting = function
                .metric("max_nesting_depth")
                .map(|value| value.to_string())
                .unwrap_or_else(|| "0".to_owned());
            writeln!(
                output,
                "{}:{}: warning: {} has {} NLOC, {} CCN, {} token, {} PARAM, {} length, {} ND",
                function.filename,
                function.start_line,
                function.name,
                function.nloc,
                function.cyclomatic_complexity,
                function.token_count,
                function.parameter_count(),
                function.length(),
                nesting
            )
            .expect("string write");
        }
    }
    RenderedReport::new(output, warnings.len())
}

fn is_trivial_nested_callback(function: &FunctionInfo) -> bool {
    function.name == "(anonymous)"
        && function.defined_in_function
        && function.cyclomatic_complexity == 1
}

fn write_warnings(
    output: &mut String,
    warnings: &[&FunctionInfo],
    options: &ReportOptions,
    scheme: &OutputScheme,
) {
    let thresholds = options
        .thresholds
        .iter()
        .map(|(name, value)| format!("{name} > {value}"))
        .collect::<Vec<_>>()
        .join(" or ");
    if warnings.is_empty() {
        let message = format!("No thresholds exceeded ({thresholds})");
        writeln!(output, "\n{}\n{}", "=".repeat(message.len()), message)
            .expect("string write");
        return;
    }
    let heading = format!("!!!! Warnings ({thresholds}) !!!!");
    writeln!(output, "\n{}\n{}", "=".repeat(heading.len()), heading)
        .expect("string write");
    writeln!(output, "{}", scheme.function_info_head()).expect("string write");
    for function in warnings {
        writeln!(output, "{}", scheme.function_info(function)).expect("string write");
    }
}

fn write_total(
    output: &mut String,
    warning_count: usize,
    warning_nloc: i64,
    files: &[FileInformation],
    scheme: &OutputScheme,
) {
    let all = AllResult::new(files.to_vec());
    let total = all.as_fileinfo();
    let function_count = all.function_count();
    let function_rate = warning_count as f64 / function_count as f64;
    let nloc_rate = warning_nloc as f64 / all.nloc_in_functions() as f64;
    writeln!(output, "{}", "=".repeat(90)).expect("string write");
    writeln!(
        output,
        "Total nloc  {}  Fun Cnt  Warning cnt   Fun Rt   nloc Rt",
        scheme.average_captions()
    )
    .expect("string write");
    writeln!(output, "{}", "-".repeat(90)).expect("string write");
    writeln!(
        output,
        "{:10}{}{:9}{:13}{:10.2}{:8.2}",
        total.nloc,
        scheme.average_values(&total),
        function_count,
        warning_count,
        function_rate,
        nloc_rate
    )
    .expect("string write");
}

fn warning_functions<'a>(
    files: &'a [FileInformation],
    options: &ReportOptions,
    whitelist: &Whitelist,
) -> Vec<&'a FunctionInfo> {
    let mut result: Vec<&FunctionInfo> = files
        .iter()
        .flat_map(|file| &file.function_list)
        .filter(|function| {
            exceeds_thresholds(function, &options.thresholds) && !whitelist.matches(function)
        })
        .collect();
    if let Some(field) = options.sorting.first() {
        result.sort_by(|left, right| {
            compare_metrics(left, right, field)
                .then_with(|| left.filename.cmp(&right.filename))
                .then_with(|| left.name.cmp(&right.name))
        });
    }
    result
}

fn compare_metrics(left: &FunctionInfo, right: &FunctionInfo, field: &str) -> std::cmp::Ordering {
    match (left.metric(field), right.metric(field)) {
        (Some(left), Some(right)) => match (left.as_f64(), right.as_f64()) {
            (Some(left), Some(right)) => right
                .partial_cmp(&left)
                .unwrap_or(std::cmp::Ordering::Equal),
            _ => std::cmp::Ordering::Equal,
        },
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    }
}

fn exceeds_thresholds(function: &FunctionInfo, thresholds: &BTreeMap<String, i64>) -> bool {
    thresholds.iter().any(|(name, limit)| {
        function
            .metric(name)
            .and_then(|value| value.as_f64())
            .is_some_and(|value| value > *limit as f64)
            && !function.forgiven_metrics.contains(name)
    })
}

struct Whitelist {
    entries: Vec<(Option<String>, Vec<String>)>,
}

impl Whitelist {
    fn load(path: &str) -> Self {
        let source = fs::read_to_string(path).unwrap_or_default();
        let entries = source
            .lines()
            .map(|line| line.split('#').next().unwrap_or(""))
            .map(|line| {
                let replaced = line.replace("::", "##");
                let mut pieces = replaced.splitn(2, ':');
                let first = pieces.next().unwrap_or_default().to_owned();
                let (file, script) = match pieces.next() {
                    Some(script) => (Some(first), script.to_owned()),
                    None => (None, first),
                };
                let names = script
                    .split(',')
                    .map(|name| name.trim().replace("##", "::"))
                    .collect();
                (file, names)
            })
            .collect();
        Self { entries }
    }

    fn matches(&self, function: &FunctionInfo) -> bool {
        self.entries.iter().any(|(file, names)| {
            file.as_ref().is_none_or(|file| file == &function.filename)
                && names.contains(&function.name)
        })
    }
}
