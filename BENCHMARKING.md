# Benchmarking and correctness measurement

All performance comparisons are made against the original Python
[`lizard 1.26.2`](../lizard) implementation. The benchmark scripts use
`hyperfine 2.0.0` for wall time, CPU/user/system time, and peak RSS; they do
not add any dependency to the `lizardrs` crate. `perf` and Valgrind are
optional external profilers.

## Scripts

| Script | Purpose |
| --- | --- |
| `benches/bench.sh` | Compare `lizardrs` vs Python lizard on one corpus, optionally sweeping threads. Writes `cli.md`, `cli.csv`, `cli.json`. |
| `benches/realworld.py` | Compare both tools across the pinned multi-language corpora; supports thread lists, timeout protection, parity gating, and generates organized `summary.md`, `summary.csv`, `summary.json`, `projects.md`, and `projects.csv`. |
| `benches/corpora.py` | Fetch/check the pinned corpus manifest (`fetch`) or validate coverage/pins/checkouts (`check`). |
| `benches/golden.sh` | Byte-for-byte output comparison against Python lizard for text, CSV, XML, Checkstyle, warnings, warning-msvs, HTML (timestamp-normalized), and extensions. |
| `benches/profile.sh` | Optional Linux `perf` or Valgrind Callgrind profile of the debug binary. |

`benches/common.sh` holds the shared path/tool discovery used by the shell
scripts. `benches/bench.sh` and `benches/realworld.py` always invoke the
original Python lizard alongside `lizardrs`.

## Reproduce

```sh
# Correctness gates
just check                  # fmt, clippy, tests, FFI, layers, corpus pins, 6,661 vectors
just golden                 # golden CLI output parity against Python lizard

# Pin/fetch the 108 real-world projects (36 language categories, >=3 each)
just check-corpora
just fetch-corpora
just verify-corpora

# Single-corpus comparison vs original Python lizard
CORPUS=benches/corpora/c/redis/src THREADS="1 2 4 8 16" RUNS=5 WARMUP=2 \
  ./benches/bench.sh

# Full real-world sweep (or select --langs/--repos/--threads)
python3 benches/realworld.py --threads 1,2,4,8,16 --runs 5 --warmup 1
python3 benches/realworld.py --langs "c rust python" --repos "redis ripgrep django" \
  --threads 1,16 --runs 3 --out /tmp/lizardrs-bench

# Optional canonical CSV parity gate for selected corpora
python3 benches/realworld.py --langs go --repos cobra --parity --no-build

# Library-only microbenchmark (no process startup) and profiling
just bench-library --iterations 5 --warmup 1
MODE=perf CORPUS="$PWD/src" benches/profile.sh
MODE=callgrind CORPUS="$PWD/src" benches/profile.sh
```

## Verified results

Snapshot (2026-12-20, release LTO build):

- **Full suite:** 108 projects / 36 language categories, threads 1 and 16,
  213 valid of 216 cases; **21.97x** geometric-mean wall speedup, 22.28x median,
  7.90x CPU-time geometric mean, and 0.59x mean peak-RSS ratio (`lizardrs` vs
  Python). Three `python lizard -t 16` F# samples hit the 60 s timeout.
- **Representative thread sweep:** 10 projects / 10 languages across threads
  1/2/4/8/16, 3 runs + 1 warmup, 50/50 valid cases, **20.16x** geometric-mean
  wall speedup; per-language scaling is in `benches/results/realworld-threads/summary.md`.
- **Single corpus (`c/nginx/src`, 10 runs + 2 warmup):**
  `-t 1` 28.44 ms / 7.42 MiB vs Python 1,554.30 ms / 28.02 MiB (54.65x);
  `-t 16` 5.13 ms / 7.72 MiB vs Python 286.56 ms / 30.55 MiB (55.86x).

Generated reports are kept under `benches/results/`:

- `benches/results/realworld/summary.md` — all 108 pinned projects (threads
  1 and 16, cold process startup), compared against Python lizard with wall,
  CPU, RSS, and speedup summaries plus every case row.
- `benches/results/realworld/projects.md` — one row per project across threads
  1 and 16, with mean wall times, geometric-mean/min/max speedups, per-thread
  speedups, CPU and RSS ratios, and failure counts. Machine-readable copy:
  `benches/results/realworld/projects.csv`.
- `benches/results/realworld-threads/summary.md` — representative projects
  across threads `1,2,4,8,16`.
- `benches/results/realworld-threads/projects.md` — one row per project for
  the 10-project thread sweep (`projects.csv` alongside it).
- `benches/results/cli.md` — single-corpus hyperfine comparison with warmup.
- `benches/results/realworld/summary.json` and `summary.csv` — machine-readable
  per-case measurements; raw hyperfine JSON is retained locally under
  `raw/` and excluded from git.

The exact current numbers are in those reports; keeping them as generated
artifacts avoids stale hand-copied claims. Key expectations verified by the
runs:

- The C/C++ direct streaming path and Rust/Ruby `TokenBuf` direct paths avoid
  per-token heap allocation and beat the Python reference by tens to hundreds
  of times on cold CLI invocations, with dramatically lower RSS.
- All 36 corpus language categories have at least three real upstream
  projects; `benches/corpora.py check --fetched` verifies every pinned HEAD and
  configured source directory.
- Python lizard can be pathologically slow on some language/thread
  combinations (for example F# with 16 processes); `realworld.py` wraps every
  command with a timeout (default 60 s) and records failed samples separately
  rather than hanging forever.

## Optimization summary

- **Parallel execution (`src/runtime/executor.rs`)**: zero-dependency POSIX
  `pthread` pool with deterministic index-ordered result slots; avoids BLAZE's
  unsupported `std::thread::lifecycle::MIN` static.
- **C/C++ direct path (`src/domain/lang/clike/reader.rs`, `clike_rvalue.rs`)**:
  single-pass byte-table lexer streaming `&str` slices into `CppMachine` and
  `BorrowedReferenceClassifier` without materializing `Vec<Token>`.
- **Rust direct path (`src/domain/lang/systems/rust.rs`)**: one shared
  zero-allocation byte scanner drives both tokenization and direct analysis.
- **Ruby direct path (`src/lex/ruby_buf.rs`, `script/ruby_machine.rs`)**:
  16-byte `Copy` `LexToken` arena with zero per-token `String` allocation and
  faithful heredoc/regex/interpolation/endless-method state handling.
- **JavaScript/TypeScript (`src/domain/lang/js/`)** moves owned tokens instead
  of cloning and takes a direct context path when hooks/recording are absent.
- **Scanner/SourceBuffer (`src/lex/scan.rs`)**: portable 64-bit SWAR byte/line
  scans, 128-bit folded word hashing, zero-copy UTF-8 borrow path with
  reusable CRLF normalization buffer.
- **Condition dispatch (`src/domain/context.rs`)**: 256-bit first-byte masks
  reject non-condition tokens before comparisons.
- **Reusable worker scratch (`src/runtime/pipeline.rs`)**: per-worker
  `SourceBuffer` and `TokenBuf`; no per-token shared mutable state.
- **Duplicate detection & cache (`src/domain/ext/duplicate.rs`,
  `src/runtime/cache.rs`)**: rolling hashes plus fast hash indexes; compact
  binary cache with stat fast path and zero-clone moves.
- **Release build (`Cargo.toml`)**: LTO fat, `codegen-units = 1`, opt-level 3.
