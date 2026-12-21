# lizardrs

Zero-dependency Rust reimplementation and modern extension of **lizard
1.26.2**. Find complex functions, track thresholds in CI, and analyze 35
languages with one native binary, reusable library, and optional C ABI.

`lizardrs` matches all **6,661 / 6,661** captured upstream Python test vectors
and byte-for-byte report goldens while adding deterministic multithreading,
JSON/SARIF output, git-diff analysis, persistent caching, per-language presets,
custom languages, and a real-world benchmark suite.

## Quick start

Install with npm, Cargo, or the prebuilt installer, then analyze a repository:

```sh
npm install -g lizardrs

lizardrs -t 8 --warnings-only -C 10 lib/
```

Recorded against Express at commit `43fca52d`:

```console
$ lizardrs --warnings-only -C 15 lib
lib/response.js:126: warning: send has 71 NLOC, 23 CCN, 418 token, 1 PARAM, 97 length, 0 ND
$ echo $?
1
```

The exit status is `1` when a function exceeds a threshold, so the same command
works as a CI gate. See [GETTING_STARTED.md](docs/GETTING_STARTED.md) for a
step-by-step tutorial and [EXAMPLES.md](docs/EXAMPLES.md) for verified scans of
Flask, ripgrep, Cobra, Express, and Redis.

## Installation

| Channel | Command |
| --- | --- |
| npm (Linux x64/arm64, macOS x64/arm64, Windows x64) | `npm install -g lizardrs` |
| Cargo (Rust 1.88+) | `cargo install --locked --bin lizardrs --bin lizardrs-bench lizardrs` |
| Cargo Binstall | `cargo binstall --bin lizardrs --bin lizardrs-bench lizardrs` |
| Unix prebuilt installer | `curl -fsSL https://raw.githubusercontent.com/raulcorreia7/lizardrs/main/scripts/install.sh \| sh` |
| Windows PowerShell installer | `irm https://raw.githubusercontent.com/raulcorreia7/lizardrs/main/scripts/install.ps1 \| iex` |
| Homebrew / Scoop / AUR | Generated manifests attached to each GitHub Release |

All installers verify `SHA256SUMS.txt` before extracting files. Prebuilt
archives include `lizardrs`, `lizardrs-bench`, `liblizardrs.a` (or
`lizardrs.lib`), `include/lizardrs.h`, the license, and third-party notices.
Full channel details and environment overrides are in
[INSTALL.md](docs/INSTALL.md).

## Measured metrics

For every function, `lizardrs` reports:

```text
  NLOC    CCN   token  PARAM  length  location
```

- `NLOC`: non-blank, non-comment lines in the function.
- `CCN`: cyclomatic complexity (1 plus decision points).
- `token`: tokens consumed by the language reader.
- `PARAM`: parameter count.
- `length`: inclusive start-to-end line span.
- `location`: `function@start-end@file`.

Warnings are reported when a metric is strictly greater than its limit.
`--warnings-only` (`-w`) prints one warning per line; the default report also
includes per-file averages and totals. A function with metrics at or below the
limit does not warn.

The default CLI thresholds are CCN `15`, length `1000`, parameters `100`,
NLOC `1000000`, nesting depth `7`, nested structures `3`, and cognitive
complexity `15`. Extension-specific thresholds (`-N`, `--NS`, `--CogC`) require
their extension flag.

## Features

- **Compatibility:** exact `lizard 1.26.2` behavior verified by 6,661 upstream
  vectors (`cargo run --release --bin original_suite`) and byte-for-byte text,
  CSV, XML, Checkstyle, warnings, MSVS warnings, and timestamp-normalized HTML
  goldens (`just golden`).
- **35 language readers:** C/C++, Java, C#, Go, Rust, Python,
  JavaScript/TypeScript/TSX, Swift, Kotlin, Dart, PHP, Ruby, Lua, Perl, Zig,
  Scala, Groovy, Solidity, GDScript, TTCN-3, Objective-C, Erlang, Fortran,
  Structured Text, R, PL/SQL, COBOL, OCaml, F#, Gherkin, Twig, Vue, and Svelte.
  See [LANGUAGES.md](docs/LANGUAGES.md).
- **Zero dependencies:** Cargo `[dependencies]` is empty; core, lexing,
  discovery, caching, output, and CLI use the standard library and POSIX libc.
- **Deterministic multi-threading:** `-t N` uses index-ordered result slots and
  produces identical output to `-t 1`.
- **21 built-in extensions:** cognitive complexity, nesting depth, nested
  structures, Halstead metrics, fan-in/fan-out, duplicate detection, McCabe,
  modified CCN, outside/global functions, C preprocessor handling, statement
  and exit/goto/bool counts, word cloud, and more.
- **Modern workflows:** JSON (`--json`), SARIF 2.1.0 (`--sarif`), CSV, XML,
  Checkstyle, HTML, Git diff filtering (`--diff`, `--diff-lines`),
  content-addressed cache (`--cache`), per-language presets (`--preset`), TOML
  configuration with custom languages (`--config`), and a reusable Rust API.
- **Fast and memory-conscious:** direct streaming fast paths for C/C++, Rust,
  and Ruby, compact 16-byte tokens, reusable worker scratch buffers, and
  portable 64-bit SWAR scanners. See
  [ARCHITECTURE.md](ARCHITECTURE.md) and [DESIGN.md](DESIGN.md).

## Usage

### Analyze code and set thresholds

```sh
# Scan the current directory with all available cores
lizardrs -t 8 .

# Restrict to Python files and fail above CCN 10
lizardrs -l python -t 8 -C 10 src/

# Print only warning lines; exit 1 when any function exceeds the limit
lizardrs -C 10 --warnings-only src/

# Allow up to two warnings before failing
lizardrs -C 10 -i 2 --warnings-only src/
```

### Add extension metrics

Extensions are enabled with `-E` (repeatable); thresholds are checked with `-T`
or the matching flag. For example, cognitive complexity needs
`-E cognitive` before `--CogC` is accepted:

```sh
lizardrs -t 8 -E cognitive --CogC 10 -E nd -N 4 -E ns --NS 3 src/
lizardrs -E halstead --json src/ > halstead.json
lizardrs -E duplicate --csv src/ > duplicates.csv
```

`-m` / `--modified` is a shortcut for `-E modified`. See the complete
extension table in [CLI_REFERENCE.md](docs/CLI_REFERENCE.md#extensions).

### Machine-readable reports and CI

```sh
# Recommended per-language thresholds in JSON/SARIF
lizardrs --preset recommended --json src/ > complexity.json
lizardrs --preset recommended --sarif src/ > complexity.sarif

# Only functions touching git changes since main
lizardrs --diff origin/main --diff-lines --json . > changed-complexity.json

# Reuse a persistent cache and write an HTML report
lizardrs --cache .lizard-cache -o report.html src/

# Custom TOML config with exclusions, per-language thresholds, and custom languages
lizardrs --config lizard.toml --json src/
```

CSV output is row-oriented and headerless by default; add `-V` to include a
header. JSON reports include `schema_version`, `tool`, `preset`, `summary`,
`languages`, and `files`, with function metrics and extension `extra` values.
SARIF v2.1.0 reports contain rule definitions and results under `runs[0]`.
Output files selected with `-o` infer their format from `.json`, `.sarif`,
`.csv`, `.xml`, `.checkstyle.xml`, or `.html`.

> **Threshold scope:** text/warnings-only/MSVS/HTML warning gates evaluate the
> CLI flag map (`-C`, `-N`, `--NS`, `--CogC`, `-L`, `-a`, `-T`). JSON/SARIF
> warning gates evaluate `ProjectConfig` selected by `--preset`/`--config`
> (with `-T` overrides). Use the same threshold path as the format your CI
> consumes. Details are in
> [CONFIGURATION.md](docs/CONFIGURATION.md#threshold-scope-in-the-cli).

### Library and C ABI

```rust
use lizardrs::{Engine, LizardError, ThresholdPreset};

fn main() -> Result<(), LizardError> {
    let code = std::fs::read_to_string("src/main.py")?;
    let engine = Engine::builder()
        .threads(4)
        .preset(ThresholdPreset::Recommended)
        .extension_name("cognitive")
        .build()?;
    let file = engine.analyze_source("src/main.py", &code)?;
    println!("{} functions, {} NLOC", file.function_list.len(), file.nloc);
    Ok(())
}
```

Build with `--features ffi` for the optional panic-safe C ABI in
`include/lizardrs.h`. Runnable examples live in
[`examples/analyze.rs`](examples/analyze.rs) and
[`examples/ffi/analyze.c`](examples/ffi/analyze.c); API details are in
[LIBRARY.md](docs/LIBRARY.md).

## Real-world examples

The [EXAMPLES.md](docs/EXAMPLES.md) guide records complete commands and output
excerpts on widely used upstream projects:

| Project | Language | Focus |
| --- | --- | --- |
| ripgrep | Rust | Repository scan, 2,975 functions / 28 warnings |
| Flask | Python | Extension metrics and warnings-only gate |
| Cobra | Go | Complexity threshold and duplicate detection |
| Express | JavaScript | Single-threshold CI failure |
| Redis | C | Large-file warnings and totals |

## Benchmarks

The benchmark suite covers 108 pinned upstream projects across 36 language
categories and compares against original Python lizard with hyperfine 2.0.0:

```sh
just fetch-corpora
just bench-realworld
just bench-cli
```

Latest verified snapshot (2026-12-20, Linux x86_64 release LTO build; the
generated files under `benches/results/` are authoritative):

| Benchmark (vs Python lizard) | Hyperfine result |
| --- | --- |
| Full suite, threads 1 and 16, 1 run (213/216 valid cases) | **21.97x** geometric mean wall speedup; 22.28x median; 7.90x geometric mean CPU speedup; 0.59x mean RSS ratio |
| Representative 10-project sweep, threads 1/2/4/8/16, 3 runs + 1 warmup (50/50 cases) | **20.16x** geometric mean wall speedup |
| `c/nginx/src`, `-t 1`, 10 runs + 2 warmup | **28.44 ± 0.66 ms** vs Python 1,554.30 ± 25.70 ms (**54.65x**) |
| `c/nginx/src`, `-t 16`, 10 runs + 2 warmup | **5.13 ± 0.21 ms** vs Python 286.56 ± 3.69 ms (**55.86x**) |

![Geometric mean wall speedup by language](benches/results/realworld/speedup-by-language.svg)

![Thread scaling on real-world projects](benches/results/realworld-threads/thread-scaling.svg)

Reports: [full summary](benches/results/realworld/summary.md),
[per-project table](benches/results/realworld/projects.md),
[thread sweep](benches/results/realworld-threads/summary.md),
[per-project thread sweep](benches/results/realworld-threads/projects.md), and
[single-corpus hyperfine export](benches/results/cli.md). CSV and JSON copies
sit beside each report. Methodology and reproduction commands are in
[BENCHMARKING.md](BENCHMARKING.md) and [CORPORA.md](docs/CORPORA.md).

## Documentation

| Start here | Reference | Design and operations |
| --- | --- | --- |
| [Getting started](docs/GETTING_STARTED.md) | [CLI reference](docs/CLI_REFERENCE.md) | [Architecture](ARCHITECTURE.md) |
| [Real-world examples](docs/EXAMPLES.md) | [Configuration](docs/CONFIGURATION.md) | [Design](DESIGN.md) |
| [Installation](docs/INSTALL.md) | [Languages](docs/LANGUAGES.md) | [Benchmarking](BENCHMARKING.md) |
| [Contributing](CONTRIBUTING.md) | [Library and C ABI](docs/LIBRARY.md) | [Corpora](docs/CORPORA.md) |
| [Security](SECURITY.md) | [Release process](docs/RELEASING.md) | [Research](benches/RESEARCH.md) |
| [Code of conduct](CODE_OF_CONDUCT.md) | [Changelog](CHANGELOG.md) | [License](LICENSE) / [Third-party notices](THIRD_PARTY_NOTICES.md) |

## Verification and development

Requires Rust 1.88 or newer and Python 3.11+ for corpus tooling. The project
supports Cargo and BLAZE.

```sh
# Formatting, Clippy (default + ffi), tests, FFI tests, layer boundaries,
# corpus checks, and 6,661-vector parity
just check

# Equivalent direct commands
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo clippy --all-targets --features ffi -- -D warnings
cargo test --all-targets
cargo test --all-targets --features ffi
cargo run --release --bin original_suite
python3 scripts/check_release.py
python3 scripts/check_docs.py
```

Golden parity, benchmark, and corpus helpers:

```sh
just golden
just check-corpora
just verify-corpora
just bench-cli
just bench-realworld
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for development setup, architecture
rules, and pull request expectations.

## License

First-party `lizardrs` code is licensed under MITNC-1.0, see
[LICENSE](LICENSE). `lizardrs` reimplements and extends behavior from
[lizard 1.26.2](https://github.com/terryyin/lizard); upstream attribution and
MIT license text are in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
