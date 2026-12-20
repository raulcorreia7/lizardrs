# lizardrs

`lizardrs` is a zero-dependency Rust reimplementation and modern extension of **lizard 1.26.2** (`../lizard`) built and verified with BLAZE.

## Parity and capabilities

- **100% 1:1 oracle parity**: `6,651 / 6,651` captured original Python `lizard` test vectors pass (`0` failed, `0` unsupported, `0` parse errors) via `blaze run --bin original_suite`, and `benches/golden.sh` verifies exact byte-for-byte CLI output parity across text, warnings, CSV, XML, Checkstyle, and HTML reports.
- **Zero external dependencies**: Rust standard library only, compatible with both BLAZE and standard Cargo/rustc (release LTO).
- **Deterministic multi-threading (`-t N`)**: POSIX `pthread` worker pool with atomic work-stealing and index-ordered collection (`-t 1` and `-t N` produce byte-identical outputs and compile cleanly under BLAZE).
- **Per-language thresholds and presets (`--preset`, `--config`)**:
  - `--preset lizard` (default): exact 1:1 lizard defaults (`CCN=15`, `NLOC=1000`, `PARAM=100`).
  - `--preset recommended`: empirically backed per-language defaults (SonarSource cognitive thresholds, NIST/McCabe CCN, Clippy/SwiftLint/Detekt/RuboCop/ESLint/Pylint norms) for 20+ languages.
  - `--config FILE`: zero-dependency TOML config with per-language threshold overrides and declarative `[custom_languages.<name>]` rules (custom extensions, keywords, comment/string styles without recompiling).
- **Modern CI/CD outputs & incremental analysis**:
  - `--json` (structured JSON report with per-language summaries) and `--sarif` (SARIF v2.1.0 for GitHub Code Scanning / IDEs).
  - `--diff [REF]` and `--diff-lines` (git-diff incremental PR analysis filtering files or changed-hunk functions only).
  - `--cache DIR` (single-file compact binary persistent cache with `(size, mtime_ns)` stat fast-path and exact content-hash dedup).
  - Symlink-cycle hardening via `(dev, ino)` ancestor tracking.
- **Public extensible library API (`lizardrs::engine::EngineBuilder`)**: clean builder over `ReaderSpec`, `Extension`, `Executor`, `ProjectConfig`, `AnalysisCache`, and output renderers.

## Build and verify

```sh
blaze check
blaze build
blaze test
blaze run --bin original_suite
benches/golden.sh
```

Run the CLI:

```sh
blaze run --bin lizardrs -- [options] [PATH or FILE] ...
```

Examples:

```sh
# 1:1 lizard compatibility
blaze run --bin lizardrs -- -t 16 -C 10 src
blaze run --bin lizardrs -- --csv -V src > report.csv
blaze run --bin lizardrs -- --checkstyle src > checkstyle.xml

# Modern extensions (opt-in)
blaze run --bin lizardrs -- -t 16 --preset recommended --sarif src > results.sarif
blaze run --bin lizardrs -- --diff origin/main --diff-lines --json
blaze run --bin lizardrs -- -t 16 --cache .lizard-cache --csv src
```

## Measured performance (Hyperfine, release LTO vs Python lizard 1.26.2)

| Corpus | `lizardrs` warm cache | `lizardrs -t 16` cold | `lizardrs -t 1` cold | Python `-t 16` | Python `-t 1` | Speedup |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| C/C++ `crispy-doom/src` (545 files, 10.3 MB, 5,458 fns) | **6.5 ms** (11.1 MiB) | **7.4 ms** (8.5 MiB) | 49.6 ms (8.2 MiB) | 328.2 ms (32.2 MiB) | 1,998.7 ms (29.4 MiB) | **270x cold / 309.5x cached** |
| Rust `lizardrs/src` (~1.2 MB) | **2.4 ms** (6.1 MiB) | **7.1 ms** (27.5 MiB) | — | — | 493.8 ms (27.7 MiB) | **74.2x cold / 207.4x cached** |
| Python `lizard/lizard_languages` | — | **3.5 ms** (11.9 MiB) | — | — | 157.0 ms (26.1 MiB) | **44.5x cold** |
| Incremental 1-file PR check vs full-repo Python | — | **0.5 ms** (5.9 MiB) | — | — | 1,993.0 ms (29.5 MiB) | **4,022x** |

See [BENCHMARKING.md](BENCHMARKING.md) for reproduction commands and [DESIGN.md](DESIGN.md) / [ARCHITECTURE.md](ARCHITECTURE.md) for module boundaries.
