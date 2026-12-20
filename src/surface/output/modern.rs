use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::core::config::ProjectConfig;
use crate::core::model::{FileInfo, MetricValue};

fn push_json_escaped(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                write!(out, "\\u{:04x}", c as u32).expect("json escape");
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn push_metric_json(out: &mut String, value: &MetricValue) {
    match value {
        MetricValue::Integer(n) => write!(out, "{n}").expect("write int"),
        MetricValue::Float(f) => {
            if f.is_finite() {
                write!(out, "{f}").expect("write float");
            } else {
                out.push_str("null");
            }
        }
        MetricValue::Boolean(b) => out.push_str(if *b { "true" } else { "false" }),
        MetricValue::Text(t) => push_json_escaped(out, t),
        MetricValue::None => out.push_str("null"),
    }
}

/// Rich structured JSON report with per-file metrics, per-language summary,
/// and per-function threshold violations.
pub fn json_report(
    files: &[FileInfo],
    config: &ProjectConfig,
    cli_thresholds: &BTreeMap<String, i64>,
) -> String {
    let mut out = String::with_capacity(files.len() * 512 + 512);
    let mut total_nloc: i64 = 0;
    let mut total_functions: usize = 0;
    let mut total_warnings: usize = 0;
    let mut total_ccn: i64 = 0;
    let mut lang_stats: BTreeMap<String, (usize, usize, i64, usize)> = BTreeMap::new();

    for file in files {
        total_nloc += file.nloc;
        total_functions += file.function_list.len();
        let lang = file
            .language_names
            .first()
            .cloned()
            .unwrap_or_else(|| "unknown".to_owned());
        let entry = lang_stats.entry(lang).or_insert((0, 0, 0, 0));
        entry.0 += 1;
        entry.1 += file.function_list.len();
        entry.2 += file.nloc;
        for func in &file.function_list {
            total_ccn += func.cyclomatic_complexity;
            let viols = config.violated_thresholds(func, &file.language_names, cli_thresholds);
            if !viols.is_empty() {
                total_warnings += 1;
                entry.3 += 1;
            }
        }
    }

    let avg_ccn = if total_functions > 0 {
        total_ccn as f64 / total_functions as f64
    } else {
        0.0
    };
    let preset_name = match config.preset {
        crate::core::config::ThresholdPreset::Lizard => "lizard",
        crate::core::config::ThresholdPreset::Recommended => "recommended",
    };

    out.push_str("{\n  \"schema_version\": \"1.0\",\n  \"tool\": \"lizardrs\",\n  \"preset\": ");
    push_json_escaped(&mut out, preset_name);
    write!(
        out,
        ",\n  \"summary\": {{\n    \"files\": {},\n    \"functions\": {},\n    \"total_nloc\": {},\n    \"avg_ccn\": {:.2},\n    \"warnings\": {}\n  }},\n  \"languages\": {{",
        files.len(),
        total_functions,
        total_nloc,
        avg_ccn,
        total_warnings
    )
    .expect("json summary");

    for (idx, (lang, (fcount, fncount, nloc, warns))) in lang_stats.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push_str("\n    ");
        push_json_escaped(&mut out, lang);
        write!(
            out,
            ": {{\"files\": {fcount}, \"functions\": {fncount}, \"nloc\": {nloc}, \"warnings\": {warns}}}"
        )
        .expect("json lang");
    }
    if !lang_stats.is_empty() {
        out.push_str("\n  ");
    }
    out.push_str("},\n  \"files\": [");

    for (fidx, file) in files.iter().enumerate() {
        if fidx > 0 {
            out.push(',');
        }
        out.push_str("\n    {\n      \"filename\": ");
        push_json_escaped(&mut out, &file.filename);
        out.push_str(",\n      \"languages\": [");
        for (lidx, l) in file.language_names.iter().enumerate() {
            if lidx > 0 {
                out.push_str(", ");
            }
            push_json_escaped(&mut out, l);
        }
        write!(
            out,
            "],\n      \"nloc\": {},\n      \"token_count\": {},\n      \"functions\": [",
            file.nloc, file.token_count
        )
        .expect("json file");

        for (idx, func) in file.function_list.iter().enumerate() {
            if idx > 0 {
                out.push(',');
            }
            let viols = config.violated_thresholds(func, &file.language_names, cli_thresholds);
            out.push_str("\n        {\n          \"name\": ");
            push_json_escaped(&mut out, &func.name);
            out.push_str(",\n          \"long_name\": ");
            push_json_escaped(&mut out, &func.long_name);
            write!(
                out,
                ",\n          \"start_line\": {},\n          \"end_line\": {},\n          \"nloc\": {},\n          \"length\": {},\n          \"ccn\": {},\n          \"token_count\": {},\n          \"parameter_count\": {}",
                func.start_line,
                func.end_line,
                func.nloc,
                func.length(),
                func.cyclomatic_complexity,
                func.token_count,
                func.parameter_count()
            )
            .expect("json fn");

            if !func.extra.is_empty() {
                out.push_str(",\n          \"extra\": {");
                for (eidx, (k, v)) in func.extra.iter().enumerate() {
                    if eidx > 0 {
                        out.push_str(", ");
                    }
                    push_json_escaped(&mut out, k);
                    out.push_str(": ");
                    push_metric_json(&mut out, v);
                }
                out.push('}');
            }
            if !viols.is_empty() {
                out.push_str(",\n          \"warnings\": [");
                for (vidx, (metric, actual, limit)) in viols.iter().enumerate() {
                    if vidx > 0 {
                        out.push_str(", ");
                    }
                    out.push_str("{\"metric\": ");
                    push_json_escaped(&mut out, metric);
                    write!(out, ", \"actual\": {actual}, \"limit\": {limit}}}").expect("json viol");
                }
                out.push(']');
            }
            out.push_str("\n        }");
        }
        if !file.function_list.is_empty() {
            out.push_str("\n      ");
        }
        out.push_str("]\n    }");
    }
    if !files.is_empty() {
        out.push_str("\n  ");
    }
    out.push_str("]\n}\n");
    out
}

/// SARIF v2.1.0 report for GitHub Code Scanning, VS Code SARIF Viewer, and CI gates.
pub fn sarif_report(
    files: &[FileInfo],
    config: &ProjectConfig,
    cli_thresholds: &BTreeMap<String, i64>,
) -> String {
    let mut out = String::with_capacity(4096);
    out.push_str("{\n  \"$schema\": \"https://json.schemastore.org/sarif-2.1.0.json\",\n  \"version\": \"2.1.0\",\n  \"runs\": [\n    {\n      \"tool\": {\n        \"driver\": {\n          \"name\": \"lizardrs\",\n          \"version\": \"");
    out.push_str(crate::core::VERSION);
    out.push_str("\",\n          \"informationUri\": \"https://github.com/raulcorreia7/lizardrs\",\n          \"rules\": [\n");
    let rules = [
        ("lizard/cyclomatic_complexity", "High cyclomatic complexity"),
        ("lizard/nloc", "Function exceeds NLOC threshold"),
        ("lizard/parameter_count", "Too many function parameters"),
        ("lizard/length", "Function exceeds line length threshold"),
        (
            "lizard/token_count",
            "Function exceeds token count threshold",
        ),
        ("lizard/max_nesting_depth", "Excessive nesting depth"),
        (
            "lizard/max_nested_structures",
            "Excessive nested control structures",
        ),
        ("lizard/cognitive_complexity", "High cognitive complexity"),
    ];
    for (idx, (id, desc)) in rules.iter().enumerate() {
        if idx > 0 {
            out.push_str(",\n");
        }
        out.push_str("            {\"id\": ");
        push_json_escaped(&mut out, id);
        out.push_str(", \"shortDescription\": {\"text\": ");
        push_json_escaped(&mut out, desc);
        out.push_str("}}");
    }
    out.push_str("\n          ]\n        }\n      },\n      \"results\": [");

    let mut result_count = 0_usize;
    for file in files {
        let uri = file.filename.trim_start_matches("./");
        for func in &file.function_list {
            let viols = config.violated_thresholds(func, &file.language_names, cli_thresholds);
            for (metric, actual, limit) in viols {
                if result_count > 0 {
                    out.push(',');
                }
                result_count += 1;
                let rule_id = format!("lizard/{metric}");
                let message = format!(
                    "Function '{}' has {} = {} (threshold: {})",
                    func.name, metric, actual, limit
                );
                out.push_str("\n        {\n          \"ruleId\": ");
                push_json_escaped(&mut out, &rule_id);
                out.push_str(
                    ",\n          \"level\": \"warning\",\n          \"message\": {\"text\": ",
                );
                push_json_escaped(&mut out, &message);
                out.push_str("},\n          \"locations\": [\n            {\n              \"physicalLocation\": {\n                \"artifactLocation\": {\"uri\": ");
                push_json_escaped(&mut out, uri);
                write!(
                    out,
                    "}},\n                \"region\": {{\"startLine\": {}, \"endLine\": {}}}\n              }}\n            }}\n          ]\n        }}",
                    func.start_line.max(1),
                    func.end_line.max(func.start_line.max(1))
                )
                .expect("sarif region");
            }
        }
    }
    if result_count > 0 {
        out.push_str("\n      ");
    }
    out.push_str("]\n    }\n  ]\n}\n");
    out
}
