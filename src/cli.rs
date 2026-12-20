use crate::cache::AnalysisCache;
use crate::config::{ProjectConfig, ThresholdPreset};
use crate::discovery::read_source;
use crate::extensions::get_extensions;
use crate::git_diff::collect_git_diff;
use crate::output::{html, modern, structured, text, OutputScheme, RenderedReport, ReportOptions};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const VERSION: &str = "1.26.2";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Printer {
    Text,
    Warnings,
    Msvs,
    Xml,
    Csv,
    Html,
    Checkstyle,
    Json,
    Sarif,
}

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
        options.exclude.extend(project_config.exclude_patterns.clone());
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

    let extensions = get_extensions(&options.extension_names)?;
    let scheme = OutputScheme::for_extensions(&extensions);
    validate_fields(&options, &scheme)?;
    let explicit_cli_thresholds = options.thresholds.clone();
    apply_default_thresholds(&mut options);
    infer_output_printer(&mut options);

    let (mut files, text_rows) = if options.paths.is_empty() && git_diff_selection.is_some() {
        (Vec::new(), None)
    } else if options.cache_dir.is_some() || !project_config.custom_languages.is_empty() {
        let cache = match &options.cache_dir {
            Some(dir) => Some(AnalysisCache::open(dir, &options.extension_names)?),
            None => None,
        };
        let mut engine_builder = crate::engine::EngineBuilder::new()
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
            let _ = cache;
            engine_builder = engine_builder.cache_dir(dir);
        }
        let engine = engine_builder.build()?;
        let analyzed = engine.analyze_paths(&options.paths);
        (analyzed, None)
    } else if options.printer == Printer::Text {
        let (files, rows) = crate::analyzer::analyze_paths_with_extensions_text_threads(
            &options.paths,
            &options.exclude,
            &options.languages,
            options.use_gitignore,
            &extensions,
            options.working_threads,
        );
        (files, Some(rows))
    } else {
        (
            crate::analyzer::analyze_paths_with_extensions_threads(
                &options.paths,
                &options.exclude,
                &options.languages,
                options.use_gitignore,
                &extensions,
                options.working_threads,
            ),
            None,
        )
    };
    if options.diff_lines_only {
        if let Some(diff) = &git_diff_selection {
            diff.filter_functions(&mut files);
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
    let report = if extensions.iter().any(|extension| extension.silent_all_others()) {
        RenderedReport::new(String::new(), 0)
    } else {
        match options.printer {
        Printer::Text => text::render_with_rows(
            &files,
            text_rows.as_deref().unwrap_or(files.as_slice()),
            &report_options,
            &scheme,
        ),
        Printer::Warnings => text::render_warnings(&files, &report_options, &scheme, false),
        Printer::Msvs => text::render_warnings(&files, &report_options, &scheme, true),
        Printer::Xml => RenderedReport::new(structured::xml(&files, options.verbose), 0),
        Printer::Csv => RenderedReport::new(
            structured::csv_with_scheme(&files, options.verbose, &scheme),
            0,
        ),
        Printer::Html => RenderedReport::new(
            html::render(&files, &report_options),
            text::count_warnings(&files, &report_options),
        ),
        Printer::Checkstyle => RenderedReport::new(structured::checkstyle(&files), 0),
        Printer::Json => {
            let warn_count = count_config_warnings(&files, &project_config, &explicit_cli_thresholds);
            RenderedReport::new(
                modern::json_report(&files, &project_config, &explicit_cli_thresholds),
                warn_count,
            )
        }
        Printer::Sarif => {
            let warn_count = count_config_warnings(&files, &project_config, &explicit_cli_thresholds);
            RenderedReport::new(
                modern::sarif_report(&files, &project_config, &explicit_cli_thresholds),
                warn_count,
            )
        }
        }
    };

    if let Some(path) = options.output_file.as_deref() {
        fs::write(path, report.output)
            .map_err(|_| format!("Error: failed to open output file '{path}'\n."))?;
    } else if matches!(options.printer, Printer::Warnings | Printer::Msvs)
        && options.warnings_to_stderr
    {
        eprint!("{}", report.output);
    } else {
        print!("{}", report.output);
    }
    if !report.warning_output.is_empty() {
        eprint!("{}", report.warning_output);
    }
    for extension in &extensions {
        extension.print_result();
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
            .map_or((argument.as_str(), None), |(name, value)| (name, Some(value)));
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
                    &["-C", "-N", "-L", "-a", "-i", "-t", "-f", "-o", "-W", "-l", "-x", "-E", "-s", "-T"],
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
    if field.is_empty() || !limit.trim().chars().all(|character| character.is_ascii_digit()) {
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
    options.thresholds.entry("length".to_owned()).or_insert(options.length);
    options.thresholds.entry("nloc".to_owned()).or_insert(1_000_000);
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
        if lower.ends_with(".checkstyle.xml") {
            options.printer = inferred;
        } else if !options.explicit_printer {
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
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524
        - day_of_era / 146_096)
        / 365;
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

fn count_config_warnings(
    files: &[crate::model::FileInformation],
    config: &ProjectConfig,
    cli_thresholds: &BTreeMap<String, i64>,
) -> usize {
    let mut count = 0;
    for file in files {
        for func in &file.function_list {
            if !config
                .violated_thresholds(func, &file.language_names, cli_thresholds)
                .is_empty()
            {
                count += 1;
            }
        }
    }
    count
}

fn print_help() {
    println!("usage: lizard [options] [PATH or FILE] [PATH] ...\n");
    println!("lizard is an extensible Cyclomatic Complexity Analyzer for many programming");
    println!("languages including C/C++ (doesn't require all the header files).\n");
    println!("options:\n  -h, --help            show this help message and exit\n  --version             show program's version number and exit\n  -l, --languages       list of programming languages\n  -V, --verbose         output long function names\n  -C, --CCN             cyclomatic complexity threshold (default: 15)\n  -N, --ND              nesting depth threshold (default: 7)\n  --NS                  nested structures threshold (default: 3)\n  --CogC                cognitive complexity threshold (default: 15)\n  -o, --output_file     output file\n  -w, --warnings_only   show warnings only\n  -X, --xml             XML output\n  --csv                 CSV output\n  -H, --html            HTML output\n  --checkstyle          Checkstyle XML output\n  --json                structured JSON output\n  --sarif               SARIF v2.1.0 output\n  --preset NAME         threshold preset: lizard (1:1 default) or recommended\n  --config FILE         per-language TOML config & custom language rules\n  --diff [REF]          analyze only git-modified files\n  --diff-lines          filter functions to those touching git diff hunks\n  --cache DIR           content-addressed persistent analysis cache");
}
