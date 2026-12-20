# Benchmarking and correctness measurement

The benchmark scripts compare `lizardrs` with the original Python
[`lizard 1.26.2`](https://github.com/terryyin/lizard) implementation. They invoke `hyperfine 2.0.0`
for wall-clock time, CPU/user/system time, and peak RSS, and read the figures
from hyperfine's JSON summary. Benchmark tooling adds no crate dependency to
`lizardrs`. `perf` and Valgrind are optional external profilers.

## Scripts

| Script | Purpose |
| --- | --- |
| `benches/bench.sh` | Compare both tools on one corpus and write hyperfine's own `cli.md`, `cli.csv`, and `cli.json`. |
| `benches/realworld.py` | Run hyperfine across pinned multi-language corpora and write summary, per-project, CSV, and JSON reports. |
| `benches/charts.py` | Render the SVG speedup and thread-scaling charts from `summary.json`. |
| `benches/corpora.py` | Fetch pinned corpora and validate coverage, pins, and checkouts. |
| `benches/golden.sh` | Compare golden text, CSV, XML, Checkstyle, warnings, MSVS, HTML, and extension output with Python lizard. |
| `benches/profile.sh` | Optional Linux `perf` or Valgrind Callgrind profile of the debug binary. |

`benches/common.sh` holds shared path and tool discovery for the shell scripts.

## Reproduce

```sh
# Correctness gates
just check                  # fmt, clippy, tests, FFI, layers, corpus checks, docs, 6,661 vectors
just golden                 # golden output parity against Python lizard

# Pin and fetch the 108 real-world projects (36 language categories, >=3 each)
just check-corpora
just fetch-corpora
just verify-corpora

# Single-corpus comparison with hyperfine
CORPUS=benches/corpora/c/redis/src THREADS="1 2 4 8 16" RUNS=5 WARMUP=2 \
  ./benches/bench.sh

# Full suite or selected corpora with hyperfine
python3 benches/realworld.py --threads 1,2,4,8,16 --runs 5 --warmup 1
python3 benches/realworld.py --langs "c rust python" --repos "redis ripgrep django" \
  --threads 1,16 --runs 3 --out /tmp/lizardrs-bench

# Canonical CSV parity gate for selected corpora
python3 benches/realworld.py --langs go --repos cobra --parity --no-build

# Library-only microbenchmark and profiling
just bench-library --iterations 5 --warmup 1
MODE=perf CORPUS="$PWD/src" benches/profile.sh
MODE=callgrind CORPUS="$PWD/src" benches/profile.sh
```

## Generated reports

The files under `benches/results/` are the source of truth for measured
figures. The benchmark scripts generate them without hand editing:

- `benches/results/realworld/summary.md`, `summary.csv`, `summary.json`:
  every case for all 108 projects at threads 1 and 16. Timing, CPU, user,
  system, and RSS values are hyperfine summary means; wall time also has
  standard deviation, median, minimum, and maximum. Failed commands are
  excluded from timing figures and speedup.
- `benches/results/realworld/projects.md` and `projects.csv`: one row per
  project across threads 1 and 16.
- `benches/results/realworld/speedup-by-language.svg`: geometric mean wall
  speedup by language.
- `benches/results/realworld-threads/summary.md`, `summary.csv`,
  `summary.json`: the 10-project thread sweep across threads 1, 2, 4, 8, and 16.
- `benches/results/realworld-threads/projects.md`, `projects.csv`: per-project
  rows for the thread sweep.
- `benches/results/realworld-threads/thread-scaling.svg`: per-project lines
  and the geometric mean across projects by thread count.
- `benches/results/cli.md`, `cli.csv`, `cli.json`: hyperfine's own export for
  one corpus with warmup.

Raw hyperfine JSON is written under `raw/` and excluded from git. Regenerate
charts from an existing report with:

```sh
python3 benches/charts.py --results benches/results/realworld
```

## Verified snapshot

Measured on 2026-12-20 with hyperfine 2.0.0 on Linux x86_64, release LTO build:

| Benchmark (vs Python lizard) | Hyperfine result |
| --- | --- |
| Full suite: 108 projects, threads 1 and 16, 1 run (213/216 valid cases) | **21.97x** geometric mean wall speedup; 22.28x median; 7.90x geometric mean CPU speedup; 0.59x mean RSS ratio |
| Representative thread sweep: 10 projects, threads 1/2/4/8/16, 3 runs + 1 warmup (50/50 cases) | **20.16x** geometric mean wall speedup |
| `c/nginx/src`, `-t 1`, 10 runs + 2 warmup | `lizardrs` 28.44 ± 0.66 ms vs Python 1,554.30 ± 25.70 ms (**54.65x**) |
| `c/nginx/src`, `-t 16`, 10 runs + 2 warmup | `lizardrs` 5.13 ± 0.21 ms vs Python 286.56 ± 3.69 ms (**55.86x**) |

![Geometric mean wall speedup by language](benches/results/realworld/speedup-by-language.svg)

![Thread scaling on real-world projects](benches/results/realworld-threads/thread-scaling.svg)

Read the generated reports for full tables and hyperfine statistics:
[full summary](benches/results/realworld/summary.md),
[per-project table](benches/results/realworld/projects.md),
[thread sweep](benches/results/realworld-threads/summary.md),
[per-project thread sweep](benches/results/realworld-threads/projects.md), and
[single-corpus hyperfine export](benches/results/cli.md).

## Measurement notes

- The direct C/C++ streaming path and Rust/Ruby `TokenBuf` paths avoid
  per-token heap allocation. Each of the 36 language categories has at least
  one valid case where `lizardrs` is faster than Python lizard on cold CLI
  wall time in the snapshot.
- `benches/corpora.py check --fetched` verifies every pinned HEAD and
  configured source directory. All 36 categories have at least three upstream
  projects.
- Python lizard can become slow on some language and thread combinations, for
  example F# with 16 processes. `realworld.py` applies a command timeout
  (default 60 s) and records failed samples separately. Three Python F# samples
  hit the 60 s timeout in the full snapshot; no `lizardrs` sample failed.

## Optimization summary

| Area | Implementation |
| --- | --- |
| Parallel execution | `src/runtime/executor.rs` uses a zero-dependency POSIX `pthread` pool with deterministic index-ordered result slots. |
| C/C++ direct path | `src/domain/lang/clike/reader.rs` and `clike_rvalue.rs` stream `&str` slices through a single-pass byte-table lexer into `CppMachine` and `BorrowedReferenceClassifier` without materializing `Vec<Token>`. |
| Rust direct path | `src/domain/lang/systems/rust.rs` uses one shared zero-allocation byte scanner for tokenization and direct analysis. |
| Ruby direct path | `src/lex/ruby_buf.rs` and `script/ruby_machine.rs` use a 16-byte `Copy` `LexToken` arena without per-token `String` allocation, with explicit heredoc, regex, interpolation, and endless-method state handling. |
| JavaScript and TypeScript | `src/domain/lang/js/` moves owned tokens instead of cloning and takes a direct path when hooks are absent. |
| Scanner and source buffer | `src/lex/scan.rs` uses portable 64-bit SWAR byte and line scans, 128-bit folded word hashing, a zero-copy UTF-8 borrow path, and a reusable CRLF normalization buffer. |
| Condition dispatch | `src/domain/context.rs` uses 256-bit first-byte masks to reject non-condition tokens before comparisons. |
| Worker scratch | `src/runtime/pipeline.rs` reuses a `SourceBuffer` and `TokenBuf` per worker with no shared mutable per-token state. |
| Duplicate detection and cache | `src/domain/ext/duplicate.rs` and `src/runtime/cache.rs` use rolling hashes, fast hash indexes, and a compact binary cache with a stat fast path. |
| Release build | `Cargo.toml` sets LTO fat, `codegen-units = 1`, and opt-level 3. |
