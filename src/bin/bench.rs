use lizardrs::{BenchmarkConfig, run_benchmark};
use std::env;
use std::process;

fn main() {
    if let Err(error) = run() {
        eprintln!("error: {error}");
        process::exit(2);
    }
}

fn run() -> Result<(), String> {
    let mut config = BenchmarkConfig::default();
    let mut label = "corpus".to_owned();
    let mut arguments = env::args().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "-h" | "--help" => {
                print_usage();
                return Ok(());
            }
            "--corpus" => config.paths.push(value(&mut arguments, "--corpus")?),
            "--exclude" => config.exclude.push(value(&mut arguments, "--exclude")?),
            "--language" => config.languages.push(value(&mut arguments, "--language")?),
            "--extension" => config
                .extension_names
                .push(value(&mut arguments, "--extension")?),
            "--label" => label = value(&mut arguments, "--label")?,
            "--iterations" => {
                config.iterations =
                    parse_usize(&value(&mut arguments, "--iterations")?, "--iterations")?;
                if config.iterations == 0 {
                    return Err("--iterations must be positive".to_owned());
                }
            }
            "--warmup" => {
                config.warmup = parse_usize(&value(&mut arguments, "--warmup")?, "--warmup")?
            }
            "--profile" => config.profile = true,
            "--threads" => {
                config.threads = parse_usize(&value(&mut arguments, "--threads")?, "--threads")?;
                if config.threads == 0 {
                    return Err("--threads must be positive".to_owned());
                }
            }
            "--no-gitignore" => config.use_gitignore = false,
            _ if !argument.starts_with('-') => config.paths.push(argument),
            _ => return Err(format!("unrecognized argument '{argument}'")),
        }
    }
    if config.paths.is_empty() {
        config.paths.push(".".to_owned());
    }
    let result = run_benchmark(config)?;
    print!("{}", result.to_csv(&label));
    Ok(())
}

fn value<I>(arguments: &mut I, option: &str) -> Result<String, String>
where
    I: Iterator<Item = String>,
{
    arguments
        .next()
        .ok_or_else(|| format!("{option} expects a value"))
}

fn parse_usize(value: &str, option: &str) -> Result<usize, String> {
    value
        .parse()
        .map_err(|_| format!("{option} expects a non-negative integer"))
}

fn print_usage() {
    println!(
        "lizardrs-bench [options] [PATH ...]\n\n  --corpus PATH       Add a corpus path (repeatable)\n  --exclude PATTERN   Add a discovery exclusion\n  --language NAME     Select a language (repeatable)\n  --extension NAME    Load an extension (repeatable)\n  --label NAME        CSV command label\n  --iterations N      Measured iterations (default: 5)\n  --warmup N          Warmup iterations (default: 1)\n  --profile           Measure CSV rendering separately\n  --no-gitignore      Disable gitignore filtering"
    );
}
