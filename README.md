# lizardrs

`lizardrs` is a zero-dependency Rust reimplementation and modern extension of
**lizard 1.26.2** (`../lizard`). It ships a CLI, reusable library API, optional
C ABI, deterministic multi-threading, incremental cache, modern report formats,
and a pinned real-world multi-language benchmark suite.

## Highlights

- **Oracle parity:** `6,661 / 6,661` captured upstream Python tests pass
  (`vectors=6661 passed=6661 failed=0 unsupported=0 parse_errors=0`) through
  `cargo run --release --bin original_suite`. `benches/golden.sh` additionally
  compares byte-for-byte text, CSV, XML, Checkstyle, warnings, MSVS warnings,
  and timestamp-normalized HTML output against original Python lizard.
- **35 language readers, zero dependencies:** C/C++, Java, C#, Go, Rust,
  Python, JavaScript/TypeScript/TSX, Swift, Kotlin, Dart, PHP, Ruby, Lua, Perl,
  Zig, Scala, Groovy, Solidity, GDScript, TTCN-3, Objective-C, Erlang, Fortran,
  Structured Text, R, PL/SQL, COBOL, OCaml, F#, Gherkin, Twig, Vue, and Svelte.
  Cargo `[dependencies]` is empty; everything uses `std` (plus POSIX libc for
  the pthread executor and C ABI).
- **Deterministic multi-threading (`-t N`):** POSIX `pthread` workers with
  index-ordered result slots; `-t 1` and `-t N` produce identical output and
  compile cleanly under BLAZE and Cargo.
- **Direct fast paths and reusable memory:** C/C++, Rust, and Ruby stream
  source without per-token heap allocation on the extension-free path; workers
  reuse `SourceBuffer` and 16-byte `LexToken`/`TokenBuf` scratch storage;
  portable 64-bit SWAR scanners and word hashing avoid architecture-specific
  runtime detection.
- **Modern analysis features:**
  - Per-language thresholds and presets (`--preset recommended`, `--config`).
  - Declarative custom languages (`[custom_languages.<name>]` TOML).
  - JSON (`--json`) and SARIF v2.1.0 (`--sarif`) reports.
  - Git-diff incremental analysis (`--diff`, `--diff-lines`).
  - Compact binary cache (`--cache DIR`) with stat fast-path and content hash.
  - Symlink-cycle hardening via `(dev, ino)` tracking.
  - Public library facade (`EngineBuilder`, `Extension`, `Language`, `Executor`,
    `CacheStore`) and feature-gated C ABI (`--features ffi`).
- **Real-world benchmark suite:** 108 established upstream open-source projects
  across 36 language categories, at least three distinct projects per category,
  with every revision pinned in `benches/corpora.lock`. Fetch with
  `just fetch-corpora`; compare against original Python lizard with
  `just bench-realworld` or `just bench-cli`.

## Install

Prebuilt release binaries, the Rust crate, an npm package, and generated
Homebrew, Scoop, and AUR manifests are produced from the same tagged release.
Full options and verification details are in [docs/INSTALL.md](docs/INSTALL.md).

```sh
# npm (Linux x64/arm64, macOS x64/arm64, Windows x64)
npm install -g lizardrs

# Cargo (Rust 1.88 or newer)
cargo install --locked --bin lizardrs --bin lizardrs-bench lizardrs

# Unix prebuilt installer
curl -fsSL https://raw.githubusercontent.com/raulcorreia7/lizardrs/main/scripts/install.sh | sh
```

Windows PowerShell installer:

```powershell
irm https://raw.githubusercontent.com/raulcorreia7/lizardrs/main/scripts/install.ps1 | iex
```

## Verify and build

```sh
# Formatting, Clippy (default + ffi), tests, FFI tests, layer boundaries,
# corpus manifest/pins, and 6,661-vector parity.
just check

# Byte-for-byte report parity checks against Python lizard.
just golden

# Validate/fetch the pinned real-world corpora and run benchmarks.
just check-corpora
just fetch-corpora
just verify-corpora
just bench-cli
just bench-realworld
```

Equivalent direct commands:

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
cargo test --all-targets --features ffi
cargo run --release --bin original_suite
PYTHON=.venv/bin/python BLAZE=blaze sh benches/golden.sh
```

BLAZE workflow:

```sh
blaze build
blaze test
blaze run --release --bin original_suite
```

## CLI examples

```sh
# Compatibility mode
blaze run --bin lizardrs -- -t 16 -C 10 src
blaze run --bin lizardrs -- --csv -V src > report.csv
blaze run --bin lizardrs -- --checkstyle src > checkstyle.xml

# Modern extensions
blaze run --bin lizardrs -- -t 16 --preset recommended --sarif src > results.sarif
blaze run --bin lizardrs -- --diff origin/main --diff-lines --json
blaze run --bin lizardrs -- -t 16 --cache .lizard-cache --csv src
```

## Benchmarks against original Python lizard

Every benchmark script invokes the original Python `lizard` implementation
alongside `lizardrs` and reports wall time, CPU/user/system time, peak RSS, and
speedups. Verified snapshot (2026-12-20, Linux host, release LTO build):

| Benchmark (vs original Python lizard) | Verified result |
| --- | --- |
| Full 108-project suite, threads 1 + 16, 1 run (213 valid / 216 cases) | **21.97x** geomean wall; 22.28x median; 7.90x geomean CPU; 0.59x mean RSS ratio |
| Representative 10-project sweep, threads 1/2/4/8/16, 3 runs + warmup | **20.16x** geomean wall across 50 valid cases |
| `c/nginx/src` `-t 1` (10 runs + 2 warmup) | **28.44 ms / 7.42 MiB** vs 1,554.30 ms / 28.02 MiB (**54.65x**) |
| `c/nginx/src` `-t 16` (10 runs + 2 warmup) | **5.13 ms / 7.72 MiB** vs 286.56 ms / 30.55 MiB (**55.86x**) |

The F# reference (`python lizard -t 16`) exceeded the 60 s command timeout on
all three F# projects; the interrupted samples are recorded as failures in the
full report rather than hidden. Results are written as styled Markdown plus
CSV/JSON:

- [benches/results/realworld/summary.md](benches/results/realworld/summary.md)
  — all 108 projects at threads 1 and 16.
- [benches/results/realworld-threads/summary.md](benches/results/realworld-threads/summary.md)
  — representative projects across threads `1,2,4,8,16`.
- [benches/results/cli.md](benches/results/cli.md)
  — single-corpus hyperfine comparison with warmup.

See [BENCHMARKING.md](BENCHMARKING.md) for methodology, timeout handling, and
reproduction commands, and [docs/CORPORA.md](docs/CORPORA.md) for the complete
language/project catalogue.

## Design and documentation

- [ARCHITECTURE.md](ARCHITECTURE.md): five-layer architecture comparison,
  chosen design, module boundaries, and invariants.
- [DESIGN.md](DESIGN.md): data flow, contracts, reader/extension model,
  performance design, and validation.
- [BENCHMARKING.md](BENCHMARKING.md): benchmark tools, commands, corpus policy,
  and verified-report locations.
- [docs/CORPORA.md](docs/CORPORA.md): pinned real-world projects per language.
- [benches/RESEARCH.md](benches/RESEARCH.md): tool selection evidence and
  corpus policy.
- [docs/INSTALL.md](docs/INSTALL.md): npm, Cargo, prebuilt installers, Homebrew,
  Scoop, and AUR installation.
- [docs/RELEASING.md](docs/RELEASING.md): release checklist, workflow outputs,
  and publish secrets.
- [CONTRIBUTING.md](CONTRIBUTING.md): development setup, gates, architecture
  rules, and pull request expectations.
- [SECURITY.md](SECURITY.md): supported versions and private vulnerability
  reporting.
- [CHANGELOG.md](CHANGELOG.md): release history.
