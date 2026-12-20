use lizardrs::analyzer::analyze_source_code_with_extensions;
use lizardrs::executor::{available_parallelism, execute_indexed};
use lizardrs::extensions::get_extensions;
use lizardrs::model::{FileInformation, FunctionInfo, MetricValue};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::process;

struct Case {
    filename: String,
    source: String,
    extensions: Vec<String>,
    expected: String,
    tests: String,
}

enum CaseOutcome {
    Skipped,
    Passed,
    ParseError(String),
    Unsupported(String),
    Failed {
        filename: String,
        tests: String,
        extension_key: String,
        test_module: String,
        expected: String,
        actual: String,
    },
}

fn evaluate_line(line: &str, filter: Option<&str>) -> CaseOutcome {
    let case = match parse_case(line) {
        Ok(case) => case,
        Err(error) => return CaseOutcome::ParseError(format!("parse error: {error}")),
    };
    if let Some(needle) = filter {
        if !case.filename.contains(needle) && !case.tests.contains(needle) {
            return CaseOutcome::Skipped;
        }
    }
    let extensions = match get_extensions(&case.extensions) {
        Ok(extensions) => extensions,
        Err(error) => return CaseOutcome::Unsupported(error),
    };
    let file = match analyze_source_code_with_extensions(&case.filename, &case.source, &extensions)
    {
        Ok(file) => file,
        Err(error) => return CaseOutcome::ParseError(format!("Rust analysis error: {error}")),
    };
    let actual = canonical_file(&file, &case.extensions);
    if actual == case.expected {
        CaseOutcome::Passed
    } else {
        let extension_key = if case.extensions.is_empty() {
            "<core>".to_owned()
        } else {
            case.extensions.join(",")
        };
        let test_module = case
            .tests
            .split("::")
            .next()
            .unwrap_or("<unknown>")
            .to_owned();
        CaseOutcome::Failed {
            filename: case.filename,
            tests: case.tests,
            extension_key,
            test_module,
            expected: case.expected,
            actual,
        }
    }
}

fn main() {
    let path = env::var("LIZARD_VECTORS")
        .unwrap_or_else(|_| "tests/original/vectors.tsv".to_owned());
    let input = fs::read_to_string(&path).expect("read original vectors");
    let report_only = env::var_os("LIZARD_REPORT_ONLY").is_some();
    let filter = env::var("LIZARD_FILTER").ok();
    let threads = env::var("LIZARD_THREADS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or_else(available_parallelism);
    let lines: Vec<&str> = input.lines().collect();
    let outcomes = execute_indexed(lines.len(), threads, |index| {
        evaluate_line(lines[index], filter.as_deref())
    });

    let mut passed = 0_usize;
    let mut failed = 0_usize;
    let mut unsupported = 0_usize;
    let mut parse_errors = 0_usize;
    let mut failed_extensions = BTreeMap::<String, usize>::new();
    let mut failed_tests = BTreeMap::<String, usize>::new();
    let mismatch_path = env::var_os("LIZARD_MISMATCH_OUT");
    let mut mismatch_report = String::new();

    for (index, outcome) in outcomes.into_iter().enumerate() {
        match outcome {
            CaseOutcome::Skipped => {}
            CaseOutcome::Passed => passed += 1,
            CaseOutcome::ParseError(error) => {
                parse_errors += 1;
                if parse_errors <= 10 {
                    eprintln!("vector {} {error}", index + 1);
                }
            }
            CaseOutcome::Unsupported(error) => {
                unsupported += 1;
                if unsupported <= 20 {
                    eprintln!("vector {} unsupported extension: {error}", index + 1);
                }
            }
            CaseOutcome::Failed {
                filename,
                tests,
                extension_key,
                test_module,
                expected,
                actual,
            } => {
                failed += 1;
                *failed_extensions.entry(extension_key).or_default() += 1;
                *failed_tests.entry(test_module).or_default() += 1;
                if mismatch_path.is_some() {
                    writeln!(
                        mismatch_report,
                        "=== vector {} {} [{}]\nexpected:\n{}\nactual:\n{}",
                        index + 1,
                        filename,
                        tests.replace('\x1f', ","),
                        expected,
                        actual
                    )
                    .expect("string write");
                }
                if failed <= 40 {
                    eprintln!(
                        "vector {} {} [{}]\n  {}",
                        index + 1,
                        filename,
                        tests.replace('\x1f', ","),
                        first_difference(&expected, &actual)
                    );
                }
            }
        }
    }
    if let Some(path) = mismatch_path {
        fs::write(path, mismatch_report).expect("write mismatch report");
    }
    println!(
        "vectors={} passed={} failed={} unsupported={} parse_errors={}",
        passed + failed + unsupported + parse_errors,
        passed,
        failed,
        unsupported,
        parse_errors
    );
    let mut extension_summary: Vec<(String, usize)> = failed_extensions.into_iter().collect();
    extension_summary.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    for (name, count) in extension_summary.into_iter().take(20) {
        println!("failed_extension {count} {name}");
    }
    let mut test_summary: Vec<(String, usize)> = failed_tests.into_iter().collect();
    test_summary.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    for (name, count) in test_summary.into_iter().take(30) {
        println!("failed_test {count} {name}");
    }
    if !report_only && (failed > 0 || unsupported > 0 || parse_errors > 0) {
        process::exit(1);
    }
}

fn parse_case(line: &str) -> Result<Case, String> {
    let fields: Vec<&str> = line.split('\t').collect();
    if fields.len() != 5 {
        return Err(format!("expected 5 fields, got {}", fields.len()));
    }
    let extension_text = decode_hex(fields[2])?;
    let extensions = if extension_text.is_empty() {
        Vec::new()
    } else {
        extension_text
            .split(',')
            .map(str::to_owned)
            .collect()
    };
    Ok(Case {
        filename: decode_hex(fields[0])?,
        source: decode_hex(fields[1])?,
        extensions,
        expected: decode_hex(fields[3])?,
        tests: decode_hex(fields[4])?,
    })
}

fn canonical_file(file: &FileInformation, extensions: &[String]) -> String {
    let file_metrics = file_metric_names(extensions);
    let function_metrics = function_metric_names(extensions);
    let mut lines = vec![format!(
        "F|{}|{}|{}",
        file.nloc,
        file.token_count,
        canonical_file_metrics(file, &file_metrics)
    )];
    lines.extend(
        file.function_list
            .iter()
            .map(|function| canonical_function(function, &function_metrics)),
    );
    lines.join("\n")
}

fn function_metric_names(extensions: &[String]) -> BTreeSet<String> {
    let mut result = BTreeSet::new();
    for name in ["max_nesting_depth", "fan_in", "fan_out", "general_fan_out"] {
        result.insert(name.to_owned());
    }
    for extension in extensions {
        let names: &[&str] = match extension.as_str() {
            "cognitive" => &["cognitive_complexity"],
            "complextags" => &["complex_tags"],
            "dependencycount" => &["dependency_count"],
            "duplicated_param_list" => &[
                "parameter_list_duplicated_in_files",
                "parameter_list_duplicates",
            ],
            "exitcount" => &["exit_count"],
            "gotocount" => &["goto_count"],
            "halstead" => &[
                "halstead_difficulty",
                "halstead_effort",
                "halstead_volume",
            ],
            "io" => &["fan_in", "fan_out", "general_fan_out"],
            "ns" => &["max_nested_structures"],
            "statementcount" => &["statement_count"],
            _ => &[],
        };
        for name in names {
            result.insert((*name).to_owned());
        }
    }
    result
}

fn file_metric_names(extensions: &[String]) -> BTreeSet<String> {
    let mut result = BTreeSet::new();
    for extension in extensions {
        match extension.as_str() {
            "boolcount" => {
                result.insert("bool_count".to_owned());
            }
            "wordcount" => {
                result.insert("wordCount".to_owned());
            }
            _ => {}
        }
    }
    result
}

fn canonical_file_metrics(file: &FileInformation, allowed: &BTreeSet<String>) -> String {
    let mut parts = Vec::new();
    for name in allowed {
        if name == "wordCount" {
            if let Some(MetricValue::Text(json)) = file.extra.get(name) {
                parts.push(format!("{}=j{}", encode_hex(name), encode_hex(json)));
            }
        } else if let Some(value) = file.extra.get(name) {
            parts.push(format!("{}={}", encode_hex(name), encode_metric(value)));
        }
    }
    parts.join(";")
}

fn canonical_function(function: &FunctionInfo, allowed: &BTreeSet<String>) -> String {
    let parameter_names = match &function.parameter_names {
        Some(names) => encode_hex(&names.join("\x1f")),
        None => "-".to_owned(),
    };
    let forgiven = function
        .forgiven_metrics
        .iter()
        .cloned()
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "M|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        encode_hex(&function.name),
        encode_hex(&function.long_name),
        function.start_line,
        function.end_line,
        function.nloc,
        function.cyclomatic_complexity,
        function.token_count,
        function.parameter_count(),
        function.length(),
        encode_hex(&function.location()),
        encode_hex(&function.full_parameters.join("\x1f")),
        parameter_names,
        function.top_nesting_level,
        i32::from(function.defined_in_function),
        encode_hex(&forgiven),
        canonical_function_metrics(function, allowed)
    )
}

fn canonical_function_metrics(function: &FunctionInfo, allowed: &BTreeSet<String>) -> String {
    let mut parts = Vec::new();
    for name in allowed {
        if name == "complex_tags" {
            if let Some(tags) = &function.complex_tags {
                parts.push(format!(
                    "{}=j{}",
                    encode_hex(name),
                    encode_hex(&complex_tags_json(tags))
                ));
            }
        } else if let Some(value) = function.metric(name) {
            parts.push(format!("{}={}", encode_hex(name), encode_metric(&value)));
        }
    }
    parts.join(";")
}

fn encode_metric(value: &MetricValue) -> String {
    match value {
        MetricValue::Integer(value) => format!("i{value}"),
        MetricValue::Float(value) => format!("f{:016x}", value.to_bits()),
        MetricValue::Text(value) => format!("s{}", encode_hex(value)),
        MetricValue::Boolean(value) => {
            if *value {
                "b1".to_owned()
            } else {
                "b0".to_owned()
            }
        }
        MetricValue::None => "n".to_owned(),
    }
}

fn complex_tags_json(tags: &[(String, i64)]) -> String {
    let entries = tags
        .iter()
        .map(|(token, line)| format!("[{},{}]", json_string(token), line))
        .collect::<Vec<_>>()
        .join(",");
    format!("[{entries}]")
}

fn json_string(text: &str) -> String {
    let mut output = String::from("\"");
    for character in text.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            character if character.is_ascii() && !character.is_control() => output.push(character),
            character => {
                let code = character as u32;
                if code <= 0xffff {
                    write!(output, "\\u{code:04x}").expect("string write");
                } else {
                    let value = code - 0x10000;
                    let high = 0xd800 + (value >> 10);
                    let low = 0xdc00 + (value & 0x3ff);
                    write!(output, "\\u{high:04x}\\u{low:04x}").expect("string write");
                }
            }
        }
    }
    output.push('"');
    output
}

fn encode_hex(text: &str) -> String {
    let mut output = String::with_capacity(text.len() * 2);
    for byte in text.as_bytes() {
        write!(output, "{byte:02x}").expect("string write");
    }
    output
}

fn decode_hex(text: &str) -> Result<String, String> {
    if text.len() % 2 != 0 {
        return Err("odd hexadecimal length".to_owned());
    }
    let mut bytes = Vec::with_capacity(text.len() / 2);
    for index in (0..text.len()).step_by(2) {
        let byte = u8::from_str_radix(&text[index..index + 2], 16)
            .map_err(|_| "invalid hexadecimal digit".to_owned())?;
        bytes.push(byte);
    }
    String::from_utf8(bytes).map_err(|_| "decoded value is not UTF-8".to_owned())
}

fn first_difference(expected: &str, actual: &str) -> String {
    let expected_lines: Vec<&str> = expected.lines().collect();
    let actual_lines: Vec<&str> = actual.lines().collect();
    for index in 0..expected_lines.len().max(actual_lines.len()) {
        let left = expected_lines.get(index).copied().unwrap_or("<missing>");
        let right = actual_lines.get(index).copied().unwrap_or("<missing>");
        if left != right {
            return format!(
                "line {}: expected {} | actual {}",
                index + 1,
                truncate(left),
                truncate(right)
            );
        }
    }
    "canonical results differ".to_owned()
}

fn truncate(text: &str) -> String {
    text.chars().take(240).collect()
}
