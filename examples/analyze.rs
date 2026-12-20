//! Analyze one source file with the `lizardrs` library API.
//!
//! Run with:
//! `cargo run --release --example analyze -- benches/corpora/python/flask/src/flask/json/__init__.py`

use lizardrs::{Engine, LizardError, ThresholdPreset};

fn main() -> Result<(), LizardError> {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "src/lib.rs".to_owned());
    let source = std::fs::read_to_string(&path)?;
    let engine = Engine::builder()
        .threads(4)
        .preset(ThresholdPreset::Recommended)
        .extension_name("cognitive")
        .build()?;

    let file = engine.analyze_source(&path, &source)?;
    println!(
        "{}: {} NLOC, {} functions, {} tokens",
        file.filename,
        file.nloc,
        file.function_list.len(),
        file.token_count
    );
    for function in &file.function_list {
        let cognitive = function
            .extra
            .get("cognitive_complexity")
            .map(ToString::to_string)
            .unwrap_or_else(|| "-".to_owned());
        println!(
            "  {} lines {}-{}: CCN {}, CogC {}, params {}",
            function.name,
            function.start_line,
            function.end_line,
            function.cyclomatic_complexity,
            cognitive,
            function.parameter_count()
        );
    }
    Ok(())
}
