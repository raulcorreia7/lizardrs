use crate::core::config::{ProjectConfig, ThresholdPreset};
use crate::domain::ext::{ExtensionArtifact, get_extensions};
use crate::runtime::discovery::read_source;
use crate::runtime::engine::{EngineBuilder, ScanReport, ScanRequest};
use crate::runtime::git_diff::collect_git_diff;
use crate::surface::output::{
    OutputScheme, RenderedReport, ReportFormat, ReportOptions, render_report,
};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub use crate::core::VERSION;
type Printer = ReportFormat;

#[derive(Debug)]
struct Options {
    paths: Vec<String>,
    languages: Vec<String>,
    verbose: bool,
    ccn: i64,
    nd: i64,
    nd_set: bool,
    ns: i64,
    ns_set: bool,
    cogc: i64,
    cogc_set: bool,
    input_file: Option<String>,
    output_file: Option<String>,
    length: i64,
    arguments: i64,
    printer: Printer,
    explicit_printer: bool,
    warnings_to_stderr: bool,
    compact: bool,
    ignore_warnings: i64,
    exclude: Vec<String>,
    use_gitignore: bool,
    working_threads: usize,
    sorting: Vec<String>,
    thresholds: BTreeMap<String, i64>,
    whitelist: String,
    extension_names: Vec<String>,
    preset: ThresholdPreset,
    config_file: Option<String>,
    git_diff: Option<String>,
    diff_lines_only: bool,
    cache_dir: Option<String>,
    help: bool,
    version: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            paths: Vec::new(),
            languages: Vec::new(),
            verbose: false,
            ccn: 15,
            nd: 7,
            nd_set: false,
            ns: 3,
            ns_set: false,
            cogc: 15,
            cogc_set: false,
            input_file: None,
            output_file: None,
            length: 1000,
            arguments: 100,
            printer: Printer::Text,
            explicit_printer: false,
            warnings_to_stderr: false,
            compact: false,
            ignore_warnings: 0,
            exclude: Vec::new(),
            use_gitignore: true,
            working_threads: 1,
            sorting: Vec::new(),
            thresholds: BTreeMap::new(),
            whitelist: "whitelizard.txt".to_owned(),
            extension_names: Vec::new(),
            preset: ThresholdPreset::Lizard,
            config_file: None,
            git_diff: None,
            diff_lines_only: false,
            cache_dir: None,
            help: false,
            version: false,
        }
    }
}

pub fn main() -> i32 {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match run(arguments) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("{error}");
            2
        }
    }
}

pub fn validate_cli_args(arguments: Vec<String>) -> Result<(), String> {
    let mut options = parse_args(arguments)?;
    if options.help || options.version {
        return Ok(());
    }
    let extensions = get_extensions(&options.extension_names)?;
    let scheme = OutputScheme::for_extensions(&extensions);
    validate_fields(&options, &scheme)?;
    apply_default_thresholds(&mut options);
    Ok(())
}

pub fn run(arguments: Vec<String>) -> Result<i32, String> {
    let mut options = parse_args(arguments)?;
    if options.help {
        print_help();
        return Ok(0);
    }
    if options.version {
        println!("{VERSION}");
        return Ok(0);
    }
    if options.paths.is_empty() {
        options.paths.push(".".to_owned());
    }
    if let Some(input_file) = &options.input_file {
        let source = read_source(Path::new(input_file))
            .map_err(|_| format!("Error: failed to read input file '{input_file}'"))?;
        options.paths = source.lines().map(str::to_owned).collect();
    }

    let mut project_config = if let Some(cfg_path) = &options.config_file {
        ProjectConfig::load_toml_file(Path::new(cfg_path))?
    } else {
        ProjectConfig::with_preset(options.preset)
    };
    if options.preset == ThresholdPreset::Recommended && options.config_file.is_some() {
        project_config.preset = ThresholdPreset::Recommended;
    }
    if !project_config.exclude_patterns.is_empty() {
        options
            .exclude
            .extend(project_config.exclude_patterns.clone());
    }

    let git_diff_selection = if let Some(base_ref) = &options.git_diff {
        let repo_root = options
            .paths
            .first()
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
            .unwrap_or_else(|| PathBuf::from("."));
        let ref_arg = if base_ref.is_empty() {
            None
        } else {
            Some(base_ref.as_str())
        };
        let diff = collect_git_diff(&repo_root, ref_arg)?;
        options.paths = diff.file_paths();
        Some(diff)
    } else {
        None
    };

    let mut engine_builder = EngineBuilder::new()
        .config(project_config.clone())
        .threads(options.working_threads)
        .use_gitignore(options.use_gitignore);
    for lang in &options.languages {
        engine_builder = engine_builder.language(lang.clone());
    }
    for ex in &options.exclude {
        engine_builder = engine_builder.exclude(ex.clone());
    }
    for ext in &options.extension_names {
        engine_builder = engine_builder.extension_name(ext.clone());
    }
    if let Some(dir) = &options.cache_dir {
        engine_builder = engine_builder.cache_dir(dir);
    }
    let engine = engine_builder.build().map_err(|e| e.to_string())?;
    let scheme = OutputScheme::for_extensions(engine.extensions());
    validate_fields(&options, &scheme)?;
    let explicit_cli_thresholds = options.thresholds.clone();
    apply_default_thresholds(&mut options);
    infer_output_printer(&mut options);

    let mut scan_report = if options.paths.is_empty() && git_diff_selection.is_some() {
        ScanReport::default()
    } else {
        let req = ScanRequest::paths(&options.paths)
            .use_gitignore(options.use_gitignore)
            .include_text_rows(options.printer == Printer::Text);
        engine.scan(&req).map_err(|e| e.to_string())?
    };

    for diagnostic in &scan_report.diagnostics {
        write_stderr_line(diagnostic);
    }

    if options.diff_lines_only
        && let Some(diff) = &git_diff_selection
    {
        diff.filter_functions(&mut scan_report.files);
        if let Some(rows) = &mut scan_report.text_rows {
            diff.filter_functions(rows);
        }
    }

    let report_options = ReportOptions {
        verbose: options.verbose,
        compact: options.compact,
        thresholds: options.thresholds.clone(),
        sorting: options.sorting.clone(),
        whitelist: options.whitelist.clone(),
        warnings_to_stderr: options.warnings_to_stderr,
        generated_at: current_date_time(),
    };

    let report = if engine
        .extensions()
        .iter()
        .any(|extension| extension.silent_all_others())
    {
        RenderedReport::new(String::new(), 0)
    } else {
        render_report(
            &scan_report,
            options.printer,
            &report_options,
            &scheme,
            engine.config(),
            &explicit_cli_thresholds,
        )
    };

    if let Some(path) = options.output_file.as_deref() {
        fs::write(path, report.output)
            .map_err(|_| format!("Error: failed to open output file '{path}'\n."))?;
    } else if matches!(options.printer, Printer::Warnings | Printer::Msvs)
        && options.warnings_to_stderr
    {
        let mut stderr = std::io::stderr().lock();
        let _ = stderr.write_all(report.output.as_bytes());
    } else {
        let mut stdout = std::io::stdout().lock();
        let _ = stdout.write_all(report.output.as_bytes());
    }
    if !report.warning_output.is_empty() {
        let mut stderr = std::io::stderr().lock();
        let _ = stderr.write_all(report.warning_output.as_bytes());
    }
    for artifact in &scan_report.artifacts {
        match artifact {
            ExtensionArtifact::FileOutput { path, content, .. } => {
                let _ = fs::write(path, content);
            }
            _ => {
                if let Some(text) = artifact.format_stdout() {
                    let mut stdout = std::io::stdout().lock();
                    let _ = stdout.write_all(text.as_bytes());
                }
            }
        }
    }
    if 0 <= options.ignore_warnings && options.ignore_warnings < report.warning_count as i64 {
        Ok(1)
    } else {
        Ok(0)
    }
}

fn parse_args(arguments: Vec<String>) -> Result<Options, String> {
    let mut options = Options::default();
    let mut index = 0;
    let mut positional_only = false;
    while index < arguments.len() {
        let argument = &arguments[index];
        if positional_only || !argument.starts_with('-') || argument == "-" {
            options.paths.push(argument.clone());
            index += 1;
            continue;
        }
        if argument == "--" {
            positional_only = true;
            index += 1;
            continue;
        }
        let (name, attached) = argument
            .split_once('=')
            .map_or((argument.as_str(), None), |(name, value)| {
                (name, Some(value))
            });
        let mut value = |option: &str| -> Result<String, String> {
            if let Some(value) = attached {
                return Ok(value.to_owned());
            }
            if index + 1 >= arguments.len() {
                return Err(format!("Error: argument {option}: expected one argument"));
            }
            index += 1;
            Ok(arguments[index].clone())
        };
        match name {
            "-h" | "--help" => options.help = true,
            "--version" => options.version = true,
            "-V" | "--verbose" => options.verbose = true,
            "-w" | "--warnings_only" | "--warnings-only" => {
                options.printer = Printer::Warnings;
                options.explicit_printer = true;
            }
            "--warning-msvs" => {
                options.printer = Printer::Msvs;
                options.explicit_printer = true;
            }
            "--warnings-to-stderr" => options.warnings_to_stderr = true,
            "--compact" => options.compact = true,
            "-X" | "--xml" => {
                options.printer = Printer::Xml;
                options.explicit_printer = true;
            }
            "--csv" => {
                options.printer = Printer::Csv;
                options.explicit_printer = true;
            }
            "-H" | "--html" => {
                options.printer = Printer::Html;
                options.explicit_printer = true;
            }
            "--checkstyle" => {
                options.printer = Printer::Checkstyle;
                options.explicit_printer = true;
            }
            "--json" => {
                options.printer = Printer::Json;
                options.explicit_printer = true;
            }
            "--sarif" => {
                options.printer = Printer::Sarif;
                options.explicit_printer = true;
            }
            "--preset" => {
                let raw = value(name)?;
                options.preset = match raw.as_str() {
                    "lizard" => ThresholdPreset::Lizard,
                    "recommended" => ThresholdPreset::Recommended,
                    _ => {
                        return Err(format!(
                            "Error: unknown preset '{raw}' (expected 'lizard' or 'recommended')"
                        ));
                    }
                };
            }
            "--config" => options.config_file = Some(value(name)?),
            "--diff" => {
                if let Some(attached_ref) = attached {
                    options.git_diff = Some(attached_ref.to_owned());
                } else {
                    let next_is_ref = index + 1 < arguments.len()
                        && !arguments[index + 1].starts_with('-')
                        && !Path::new(&arguments[index + 1]).exists();
                    if next_is_ref {
                        index += 1;
                        options.git_diff = Some(arguments[index].clone());
                    } else {
                        options.git_diff = Some(String::new());
                    }
                }
            }
            "--diff-lines" => {
                options.diff_lines_only = true;
                if options.git_diff.is_none() {
                    options.git_diff = Some(String::new());
                }
            }
            "--cache" => options.cache_dir = Some(value(name)?),
            "--no-gitignore" => options.use_gitignore = false,
            "-m" | "--modified" => options.extension_names.push("modified".to_owned()),
            "-E" | "--extension" => {
                let extension = value(name)?;
                options.extension_names.push(extension);
            }
            "-C" | "--CCN" => options.ccn = parse_integer(&value(name)?, name)?,
            "-N" | "--ND" => {
                options.nd = parse_integer(&value(name)?, name)?;
                options.nd_set = true;
            }
            "--NS" => {
                options.ns = parse_integer(&value(name)?, name)?;
                options.ns_set = true;
            }
            "--CogC" => {
                options.cogc = parse_integer(&value(name)?, name)?;
                options.cogc_set = true;
            }
            "-L" | "--length" => options.length = parse_integer(&value(name)?, name)?,
            "-a" | "--arguments" => options.arguments = parse_integer(&value(name)?, name)?,
            "-i" | "--ignore_warnings" => {
                options.ignore_warnings = parse_integer(&value(name)?, name)?
            }
            "-t" | "--working_threads" => {
                let threads = parse_integer(&value(name)?, name)?;
                if threads <= 0 {
                    return Err("Error: working threads must be positive".to_owned());
                }
                options.working_threads = threads as usize;
            }
            "-f" | "--input_file" => options.input_file = Some(value(name)?),
            "-o" | "--output_file" => options.output_file = Some(value(name)?),
            "-W" | "--whitelist" => options.whitelist = value(name)?,
            "-l" | "--languages" => options.languages.push(value(name)?),
            "-x" | "--exclude" => options.exclude.push(value(name)?),
            "-s" | "--sort" => options.sorting.push(value(name)?),
            "-T" | "--Threshold" => {
                let threshold = value(name)?;
                let (field, limit) = parse_threshold(&threshold, name)?;
                options.thresholds.insert(field, limit);
            }
            _ => {
                if let Some(value) = short_attached_value(
                    argument,
                    &[
                        "-C", "-N", "-L", "-a", "-i", "-t", "-f", "-o", "-W", "-l", "-x", "-E",
                        "-s", "-T",
                    ],
                ) {
                    let option = &argument[..2];
                    match option {
                        "-C" => options.ccn = parse_integer(value, option)?,
                        "-N" => {
                            options.nd = parse_integer(value, option)?;
                            options.nd_set = true;
                        }
                        "-L" => options.length = parse_integer(value, option)?,
                        "-a" => options.arguments = parse_integer(value, option)?,
                        "-i" => options.ignore_warnings = parse_integer(value, option)?,
                        "-t" => {
                            let threads = parse_integer(value, option)?;
                            if threads <= 0 {
                                return Err("Error: working threads must be positive".to_owned());
                            }
                            options.working_threads = threads as usize;
                        }
                        "-f" => options.input_file = Some(value.to_owned()),
                        "-o" => options.output_file = Some(value.to_owned()),
                        "-W" => options.whitelist = value.to_owned(),
                        "-l" => options.languages.push(value.to_owned()),
                        "-x" => options.exclude.push(value.to_owned()),
                        "-E" => options.extension_names.push(value.to_owned()),
                        "-s" => options.sorting.push(value.to_owned()),
                        "-T" => {
                            let (field, limit) = parse_threshold(value, option)?;
                            options.thresholds.insert(field, limit);
                        }
                        _ => unreachable!(),
                    }
                } else {
                    return Err(format!("Error: unrecognized arguments: {argument}"));
                }
            }
        }
        index += 1;
    }
    if options.nd_set && !has_extension(&options.extension_names, "nd") {
        return Err("Error: unrecognized arguments: --ND".to_owned());
    }
    if options.ns_set && !has_extension(&options.extension_names, "ns") {
        return Err("Error: unrecognized arguments: --NS".to_owned());
    }
    if options.cogc_set && !has_extension(&options.extension_names, "cognitive") {
        return Err("Error: unrecognized arguments: --CogC".to_owned());
    }
    Ok(options)
}

fn short_attached_value<'a>(argument: &'a str, options: &[&str]) -> Option<&'a str> {
    options.iter().find_map(|option| {
        argument
            .strip_prefix(option)
            .filter(|value| !value.is_empty())
    })
}

fn parse_integer(value: &str, option: &str) -> Result<i64, String> {
    value
        .parse()
        .map_err(|_| format!("Error: argument {option}: invalid int value: '{value}'"))
}

fn parse_threshold(value: &str, option: &str) -> Result<(String, i64), String> {
    let (field, limit) = value
        .split_once('=')
        .ok_or_else(|| "Error: threshold should be like nloc=20".to_owned())?;
    let field = field.trim();
    if field.is_empty()
        || !limit
            .trim()
            .chars()
            .all(|character| character.is_ascii_digit())
    {
        return Err("Error: threshold should be like nloc=20".to_owned());
    }
    Ok((field.to_owned(), parse_integer(limit.trim(), option)?))
}

fn validate_fields(options: &Options, scheme: &OutputScheme) -> Result<(), String> {
    let columns = scheme.value_columns();
    let invalid: Vec<String> = options
        .sorting
        .iter()
        .chain(options.thresholds.keys())
        .filter(|field| !columns.contains(field))
        .cloned()
        .collect();
    if invalid.is_empty() {
        return Ok(());
    }
    Err(format!(
        "Wrong field name '{}'.\nCandidates are: {}",
        invalid.join(", "),
        columns.join(", ")
    ))
}

fn apply_default_thresholds(options: &mut Options) {
    options
        .thresholds
        .entry("cyclomatic_complexity".to_owned())
        .or_insert(options.ccn);
    if has_extension(&options.extension_names, "nd") {
        options
            .thresholds
            .entry("max_nesting_depth".to_owned())
            .or_insert(options.nd);
    }
    if has_extension(&options.extension_names, "ns") {
        options
            .thresholds
            .entry("max_nested_structures".to_owned())
            .or_insert(options.ns);
    }
    if has_extension(&options.extension_names, "cognitive") {
        options
            .thresholds
            .entry("cognitive_complexity".to_owned())
            .or_insert(options.cogc);
    }
    options
        .thresholds
        .entry("length".to_owned())
        .or_insert(options.length);
    options
        .thresholds
        .entry("nloc".to_owned())
        .or_insert(1_000_000);
    options
        .thresholds
        .entry("parameter_count".to_owned())
        .or_insert(options.arguments);
}

fn has_extension(names: &[String], expected: &str) -> bool {
    names.iter().any(|name| name.eq_ignore_ascii_case(expected))
}

fn infer_output_printer(options: &mut Options) {
    let Some(path) = options.output_file.clone() else {
        return;
    };
    let lower = path.to_lowercase();
    let inferred = if lower.ends_with(".checkstyle.xml") {
        Some(Printer::Checkstyle)
    } else if lower.ends_with(".html") {
        Some(Printer::Html)
    } else if lower.ends_with(".xml") {
        Some(Printer::Xml)
    } else if lower.ends_with(".csv") {
        Some(Printer::Csv)
    } else if lower.ends_with(".sarif") || lower.ends_with(".sarif.json") {
        Some(Printer::Sarif)
    } else if lower.ends_with(".json") {
        Some(Printer::Json)
    } else {
        None
    };
    if let Some(inferred) = inferred {
        if lower.ends_with(".checkstyle.xml") || !options.explicit_printer {
            options.printer = inferred;
        } else if options.printer != inferred {
            eprintln!("Warning: overriding output file extension.");
        }
    }
}

fn current_date_time() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let days = seconds.div_euclid(86_400);
    let daytime = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}",
        daytime / 3_600,
        (daytime % 3_600) / 60
    )
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    if month <= 2 {
        year += 1;
    }
    (year, month, day)
}

fn write_stderr_line(line: &str) {
    #[cfg(unix)]
    {
        unsafe extern "C" {
            fn write(fd: i32, buf: *const std::ffi::c_void, count: usize) -> isize;
        }
        let mut msg = String::with_capacity(line.len() + 1);
        msg.push_str(line);
        msg.push('\n');
        let bytes = msg.as_bytes();
        // SAFETY: `bytes` points to valid memory of length `bytes.len()`.
        let _ = unsafe { write(2, bytes.as_ptr().cast::<std::ffi::c_void>(), bytes.len()) };
    }
    #[cfg(not(unix))]
    {
        eprintln!("{line}");
    }
}

fn print_help() {
    println!("usage: lizardrs [options] [PATH or FILE] ...\n");
    println!("lizardrs is a zero-dependency Rust reimplementation and extension of lizard");
    println!("1.26.2, a cyclomatic complexity analyzer for 35 languages.\n");
    println!(
        "input and discovery:\n  -t, --working_threads N   worker threads (default: 1)\n  -l, --languages NAME      restrict to a language (repeatable)\n  -x, --exclude PATTERN     exclude matching paths (repeatable)\n  --no-gitignore            do not respect .gitignore files\n  -f, --input_file FILE     read newline-separated paths from FILE\n  -E, --extension NAME      enable an extension (repeatable)\n  -m, --modified            shortcut for -E modified\n  -s, --sort FIELD          sort functions by metric field\n  -W, --whitelist FILE      text warning whitelist (default: whitelizard.txt)\n\nthresholds:\n  -C, --CCN N               cyclomatic complexity limit (default: 15)\n  -N, --ND N                nesting depth limit; requires -E nd (default: 7)\n  --NS N                    nested structures limit; requires -E ns (default: 3)\n  --CogC N                  cognitive complexity limit; requires -E cognitive\n  -L, --length N            function length limit (default: 1000)\n  -a, --arguments N         parameter count limit (default: 100)\n  -T, --Threshold FIELD=N   set a metric threshold (repeatable)\n  -i, --ignore_warnings N   allow N warnings before exit status 1\n\noutput:\n  -o, --output_file FILE    write report to FILE (format inferred by suffix)\n  -w, --warnings_only       show warning lines only\n  --warning-msvs            show MSVS-style warning lines\n  --warnings-to-stderr      send warnings to stderr\n  --compact                 omit trivial callbacks from text reports\n  -V, --verbose             add CSV header and full XML signatures\n  -X, --xml                 cppncss-style XML output\n  --csv                     CSV output\n  -H, --html                HTML output\n  --checkstyle              Checkstyle XML output\n  --json                    structured JSON output\n  --sarif                   SARIF v2.1.0 output\n\nanalysis:\n  --preset NAME             threshold preset: lizard (default) or recommended\n  --config FILE             TOML config, thresholds, and custom languages\n  --diff [REF]              analyze only git-modified files\n  --diff-lines              keep functions touching changed diff hunks\n  --cache DIR               content-addressed persistent analysis cache\n  -h, --help                show this help message and exit\n  --version                 show the lizard compatibility version"
    );
}
