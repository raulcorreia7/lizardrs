# Library and C ABI

`lizardrs` exposes a shallow public Rust facade over its five-layer engine and
an optional panic-safe C ABI. The crate has no third-party dependencies.

## Cargo dependency

Use a path or git dependency until the crate is published:

```toml
[dependencies]
lizardrs = { git = "https://github.com/raulcorreia7/lizardrs" }
```

The public facade re-exports `Engine`, `EngineBuilder`, `ScanRequest`,
`ScanReport`, `FileInfo`, `FunctionInfo`, `MetricValue`, `ProjectConfig`,
`ThresholdPreset`, `LanguageThresholds`, `CustomLanguageRule`, `Extension`,
`Language`, `CacheStore`, `Executor`, `LizardError`, and the output renderers.
See the API docs at [docs.rs/lizardrs](https://docs.rs/lizardrs).

## Analyze source text

The runnable example lives at
[`examples/analyze.rs`](../examples/analyze.rs):

```rust
use lizardrs::{Engine, LizardError, ThresholdPreset};

fn main() -> Result<(), LizardError> {
    let path = std::env::args().nth(1).unwrap_or_else(|| "src/lib.rs".to_owned());
    let source = std::fs::read_to_string(&path)?;
    let engine = Engine::builder()
        .threads(4)
        .preset(ThresholdPreset::Recommended)
        .extension_name("cognitive")
        .build()?;

    let file = engine.analyze_source(&path, &source)?;
    println!(
        "{}: {} NLOC, {} functions, {} tokens",
        file.filename, file.nloc, file.function_list.len(), file.token_count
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
```

Build and run it against a real Flask source file:

```sh
cargo run --release --example analyze -- \
  benches/corpora/python/flask/src/flask/json/__init__.py
```

Recorded output:

```text
benches/corpora/python/flask/src/flask/json/__init__.py: 28 NLOC, 5 functions, 284 tokens
  dumps lines 13-44: CCN 2, CogC 1, params 2
  dump lines 47-74: CCN 2, CogC 2, params 3
  loads lines 77-105: CCN 2, CogC 1, params 2
  load lines 108-135: CCN 2, CogC 1, params 2
  jsonify lines 138-170: CCN 1, CogC 0, params 2
```

### Builder methods

`Engine::builder()` returns an `EngineBuilder` with these common methods:

| Method | Purpose |
| --- | --- |
| `.preset(ThresholdPreset::Lizard \| Recommended)` | Select threshold defaults. |
| `.config(ProjectConfig)` | Use parsed TOML config, custom languages, and thresholds. |
| `.threads(n)` | Choose deterministic worker count. |
| `.extension_name("cognitive")` | Enable a built-in stateless extension. |
| `.with_extension(Arc<dyn Extension>)` | Register a custom extension implementation. |
| `.language("python")` | Restrict scanning to a language name. |
| `.exclude("*/vendor/*")` | Add a path exclude pattern. |
| `.use_gitignore(bool)` | Toggle `.gitignore` handling. |
| `.cache_dir(path)` | Enable the persistent content-addressed cache. |
| `.custom_language(rule)` | Add a `CustomLanguageRule` programmatically. |
| `.with_language(Arc<dyn Language>)` | Register a custom Rust reader. |

`Engine::analyze_source(filename, source)` returns `Result<FileInfo,
LizardError>`. For filesystem scans, build a `ScanRequest` with
`ScanRequest::paths(paths)`, optional `.languages(...)`, `.exclude(...)`,
`.use_gitignore(bool)`, and call `engine.scan(&request)` to get a `ScanReport`
whose `.rows()` expose analyzed `FileInfo` records. `Engine::analyze_paths`
returns `Vec<FileInfo>` for simple in-memory use.

`FileInfo` exposes `filename`, `nloc`, `token_count`, `language_names`,
`function_list`, and `extra`. Each `FunctionInfo` exposes
`cyclomatic_complexity`, `nloc`, `token_count`, `parameter_count()`, `length()`,
`name`, `long_name`, `start_line`, `end_line`, `max_nesting_depth`,
`max_nested_structures`, `fan_in`, `fan_out`, `general_fan_out`,
`forgiven_metrics`, and `extra`. Extension values are `MetricValue` variants
(`Integer`, `Float`, `Text`, `Boolean`, `None`).

To format a report yourself, use `Engine::extensions()` with
`OutputScheme::for_extensions(...)` and pass the result with a `ReportOptions`
and `ReportFormat` to `lizardrs::output::render_report`, or call the
`lizardrs::run_cli`/`cli_main` entry points for CLI-equivalent behavior.

## Extending

- Enable built-in extensions by name with `.extension_name(...)`; they are
  stateless (`Send + Sync`) and return structured metrics/artifacts.
- Add a Rust `Language` implementation with `with_language` when a declarative
  `[[custom_languages]]` rule cannot describe the syntax.
- Implement `Extension` for custom per-file metrics. Extensions receive tokens
  and `AnalysisContext`, and must not perform global state mutation or direct
  side effects; return outputs through the extension contract.
- Use `Executor`/`ParallelExecutor` if embedding the runtime directly, or rely
  on `Engine::scan` for deterministic index-ordered parallelism.

## C ABI

The C ABI is compiled only with the `ffi` feature and is declared in
[`include/lizardrs.h`](../include/lizardrs.h). Build a static library and run
the checked-in C example on Linux:

```sh
cargo rustc --locked --release --features ffi --lib --crate-type staticlib
cc -std=c11 -Wall -Wextra -Werror -Iinclude \
  examples/ffi/analyze.c target/release/liblizardrs.a \
  -lpthread -ldl -lm -o analyze-c
./analyze-c | jq '.summary'
```

Recorded output:

```json
{
  "files": 1,
  "functions": 1,
  "total_nloc": 4,
  "avg_ccn": 2.00,
  "warnings": 0
}
```

The example is [`examples/ffi/analyze.c`](../examples/ffi/analyze.c). It calls
`lizard_engine_new(NULL, 4)`, analyzes an in-memory Python buffer with JSON
output, frees the returned `LizardBuffer` using `lizard_buffer_free`, and frees
the engine with `lizard_engine_free`.

### C ABI contract

| Symbol | Contract |
| --- | --- |
| `lizard_engine_new(const char *toml_config_utf8, uint32_t threads)` | Creates an opaque engine. `NULL` config selects defaults; `threads` 0 is treated as 1; returns `NULL` on invalid config. |
| `lizard_engine_free(LizardEngine *)` | Releases an engine created by `lizard_engine_new`; null-safe. |
| `lizard_analyze_buffer(engine, filename_utf8, src, src_len, format_id)` | Analyzes an in-memory UTF-8 buffer. `format_id`: 0 JSON, 1 SARIF, 2 CSV, 3 XML, 4 text, 5 Checkstyle. |
| `lizard_scan_paths(engine, const char *const *paths, size_t count, format_id)` | Scans filesystem paths and returns formatted output. |
| `lizard_buffer_free(LizardBuffer buf)` | Releases the buffer returned by an analysis/scan call. Always call it for non-null returns, including error buffers. |

`LizardBuffer.status` is `0` for success, `1` when threshold warnings are
present, and `2` for invalid arguments/runtime errors. `ptr`/`len` hold UTF-8
output (or an error message for status 2); `ptr` may be null for empty output.
The ABI validates pointers and UTF-8 inputs, catches panics, and never unwinds
across the FFI boundary. Link the platform's Rust runtime system libraries as
needed on non-Linux targets; the command above records the verified Linux
link set.
