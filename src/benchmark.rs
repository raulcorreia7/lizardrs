use crate::analyzer::analyze_files_with_extensions_ref;
use crate::discovery::get_all_source_files;
use crate::extensions::get_extensions;
use crate::model::FileInformation;
use crate::output::structured;
use std::fs;
use std::hint::black_box;
use std::time::Instant;

pub const CSV_HEADER: &str = "command,time_wall_clock_unit,time_wall_clock_mean,time_wall_clock_stddev,time_wall_clock_median,time_wall_clock_min,time_wall_clock_max,files,bytes,functions,nloc,tokens,iterations,warmup,discovery_ms,render_ms";

#[derive(Clone, Debug)]
pub struct BenchmarkConfig {
    pub paths: Vec<String>,
    pub exclude: Vec<String>,
    pub languages: Vec<String>,
    pub use_gitignore: bool,
    pub extension_names: Vec<String>,
    pub iterations: usize,
    pub warmup: usize,
    pub profile: bool,
}

impl Default for BenchmarkConfig {
    fn default() -> Self {
        Self {
            paths: Vec::new(),
            exclude: Vec::new(),
            languages: Vec::new(),
            use_gitignore: true,
            extension_names: Vec::new(),
            iterations: 5,
            warmup: 1,
            profile: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct BenchmarkResult {
    pub files: usize,
    pub bytes: u64,
    pub functions: usize,
    pub nloc: i64,
    pub tokens: i64,
    pub iterations: usize,
    pub warmup: usize,
    pub samples_ns: Vec<u64>,
    pub discovery_ns: u64,
    pub render_ns: u64,
}

impl BenchmarkResult {
    pub fn mean_ns(&self) -> f64 {
        if self.samples_ns.is_empty() {
            return 0.0;
        }
        self.samples_ns
            .iter()
            .map(|sample| *sample as f64)
            .sum::<f64>()
            / self.samples_ns.len() as f64
    }

    pub fn median_ns(&self) -> f64 {
        if self.samples_ns.is_empty() {
            return 0.0;
        }
        let mut samples = self.samples_ns.clone();
        samples.sort_unstable();
        let middle = samples.len() / 2;
        if samples.len() % 2 == 0 {
            (samples[middle - 1] as f64 + samples[middle] as f64) / 2.0
        } else {
            samples[middle] as f64
        }
    }

    pub fn stddev_ns(&self) -> Option<f64> {
        if self.samples_ns.len() < 2 {
            return None;
        }
        let mean = self.mean_ns();
        let variance = self
            .samples_ns
            .iter()
            .map(|sample| {
                let difference = *sample as f64 - mean;
                difference * difference
            })
            .sum::<f64>()
            / (self.samples_ns.len() - 1) as f64;
        Some(variance.sqrt())
    }

    pub fn min_ns(&self) -> u64 {
        self.samples_ns.iter().copied().min().unwrap_or(0)
    }

    pub fn max_ns(&self) -> u64 {
        self.samples_ns.iter().copied().max().unwrap_or(0)
    }

    pub fn to_csv(&self, command: &str) -> String {
        let fields = vec![
            csv_field(command),
            "ms".to_owned(),
            format!("{:.6}", self.mean_ns() / 1_000_000.0),
            self.stddev_ns()
                .map(|value| format!("{:.6}", value / 1_000_000.0))
                .unwrap_or_default(),
            format!("{:.6}", self.median_ns() / 1_000_000.0),
            format!("{:.6}", self.min_ns() as f64 / 1_000_000.0),
            format!("{:.6}", self.max_ns() as f64 / 1_000_000.0),
            self.files.to_string(),
            self.bytes.to_string(),
            self.functions.to_string(),
            self.nloc.to_string(),
            self.tokens.to_string(),
            self.iterations.to_string(),
            self.warmup.to_string(),
            format!("{:.6}", self.discovery_ns as f64 / 1_000_000.0),
            format!("{:.6}", self.render_ns as f64 / 1_000_000.0),
        ];
        format!("{}\n{}\n", CSV_HEADER, fields.join(","))
    }
}

pub fn run(config: BenchmarkConfig) -> Result<BenchmarkResult, String> {
    if config.iterations == 0 {
        return Err("iterations must be positive".to_owned());
    }
    get_extensions(&config.extension_names)?;

    let discovery_start = Instant::now();
    let source_files = get_all_source_files(
        &config.paths,
        &config.exclude,
        &config.languages,
        config.use_gitignore,
    );
    let discovery_ns = discovery_start.elapsed().as_nanos() as u64;
    if source_files.is_empty() {
        return Err("no source files found".to_owned());
    }

    let mut bytes = 0_u64;
    for filename in &source_files {
        let metadata = fs::metadata(filename)
            .map_err(|error| format!("failed to stat '{filename}': {error}"))?;
        bytes = bytes.saturating_add(metadata.len());
    }

    // A fresh extension graph keeps counters from leaking between measured runs.
    for _ in 0..config.warmup {
        let result = analyze_once(&source_files, &config.extension_names)?;
        black_box(result);
    }

    let mut samples = Vec::with_capacity(config.iterations);
    let mut last = None;
    for _ in 0..config.iterations {
        let start = Instant::now();
        let result = analyze_once(&source_files, &config.extension_names)?;
        let elapsed = start.elapsed().as_nanos() as u64;
        black_box(&result);
        samples.push(elapsed);
        last = Some(result);
    }
    let result = last.ok_or_else(|| "benchmark produced no result".to_owned())?;

    let (rendered, render_ns) = if config.profile {
        let start = Instant::now();
        let rendered = structured::csv(&result, false);
        (Some(rendered), start.elapsed().as_nanos() as u64)
    } else {
        (None, 0)
    };
    black_box(&rendered);

    Ok(BenchmarkResult {
        files: result.len(),
        bytes,
        functions: result
            .iter()
            .map(|file| file.function_list.len())
            .sum(),
        nloc: result.iter().map(|file| file.nloc).sum(),
        tokens: result.iter().map(|file| file.token_count).sum(),
        iterations: config.iterations,
        warmup: config.warmup,
        samples_ns: samples,
        discovery_ns,
        render_ns,
    })
}

fn analyze_once(
    files: &[String],
    extension_names: &[String],
) -> Result<Vec<FileInformation>, String> {
    let extensions = get_extensions(extension_names)?;
    Ok(analyze_files_with_extensions_ref(files, &extensions))
}

fn csv_field(value: &str) -> String {
    if value.contains(',') || value.contains('"') || value.contains('\n') || value.contains('\r') {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_owned()
    }
}
