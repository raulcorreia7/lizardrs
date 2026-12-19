use super::ReportOptions;
use crate::model::FileInformation;
use std::fmt::Write as _;

pub fn render(files: &[FileInformation], options: &ReportOptions) -> String {
    let mut output = String::from(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>Lizard code complexity report</title></head><body>\n<h2>Code Complexity Report</h2>\n<table id=\"complexityTable\">\n<thead><tr><th>File</th><th>Function name</th><th>Cyclomatic complexity</th><th>NLOC</th><th>Token count</th><th>Parameter count</th></tr></thead>\n<tbody>\n",
    );
    for file in files {
        for function in &file.function_list {
            let name = if options.verbose {
                &function.long_name
            } else {
                &function.name
            };
            writeln!(
                output,
                "<tr><td>{}</td><td class=\"function-name\">{}</td><td class=\"{}\">{}</td><td class=\"{}\">{}</td><td>{}</td><td>{}</td></tr>",
                escape(&file.filename),
                escape(name),
                threshold_class(function.cyclomatic_complexity, options, "cyclomatic_complexity"),
                function.cyclomatic_complexity,
                threshold_class(function.nloc, options, "nloc"),
                function.nloc,
                function.token_count,
                function.parameter_count()
            )
            .expect("string write");
        }
    }
    output.push_str("</tbody></table>\n</body></html>\n");
    output
}

fn threshold_class(value: i64, options: &ReportOptions, field: &str) -> &'static str {
    if options
        .thresholds
        .get(field)
        .is_some_and(|limit| value > *limit)
    {
        "greater-value"
    } else {
        "lesser-value"
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
