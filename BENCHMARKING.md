# Benchmarking and profiling

Build and test validation uses BLAZE; release CLI benchmarks compare the LTO-optimized `lizardrs` binary against Python `lizard 1.26.2` (`../lizard`) using `hyperfine 2.0.0`. `hyperfine`, `perf`, and Valgrind are external tools, not Rust dependencies.

## Reproduce

```sh
# Exact CLI output parity across text, warnings, CSV, XML, Checkstyle, HTML
benches/golden.sh

# Release LTO CLI benchmark (Rust vs Python)
TOOLCHAIN=cargo PROFILE=release RUNS=10 WARMUP=3 CORPUS=../crispy-doom/src RUST_ARGS="-t 16" benches/hyperfine.sh

# BLAZE debug CLI benchmark
RUNS=5 WARMUP=1 CORPUS=src benches/hyperfine.sh

# Library-only microbenchmark (excludes process startup and discovery)
ITERATIONS=5 WARMUP=1 benches/library.sh

# Linux perf / callgrind profiles
MODE=perf CORPUS="$PWD/src" benches/profile.sh
MODE=stat CORPUS="$PWD/src" benches/profile.sh
```

The scripts use the sibling checkouts `../lizard` and `../crispy-doom` without adding submodules. Building and execution are separate phases so compiler/launcher overhead is excluded from measured wall time.

## Verified Hyperfine measurements (2026-12-20, 10 runs, 3 warmup, `--csv`)

### C/C++ large corpus: `../crispy-doom/src` (545 files, 10.3 MB, 5,458 functions)

| Configuration | Mean wall time | Min … Max | Peak RSS | Speedup vs Python `-t 1` |
| --- | ---: | ---: | ---: | ---: |
| `lizardrs -t 16 --cache` (warm binary pack) | **6.5 ms ± 0.4 ms** | 6.0 … 7.4 ms | 11.1 MiB | **309.5x** |
| `lizardrs -t 16` (cold, zero-alloc C/C++ streaming) | **7.4 ms ± 0.4 ms** | 7.0 … 8.3 ms | **8.5 MiB** | **270.1x** (44.4x vs Python `-t 16`) |
| `lizardrs -t 1` (cold single-thread) | 49.6 ms ± 0.5 ms | 48.5 … 50.2 ms | **8.2 MiB** | **40.3x** |
| Python `lizard -t 16` | 328.2 ms ± 2.8 ms | 323.2 … 330.8 ms | 32.2 MiB | 6.1x |
| Python `lizard -t 1` | 1,998.7 ms ± 8.4 ms | 1,986.1 … 2,016.6 ms | 29.4 MiB | 1.0x |

Byte-for-byte output equivalence between `lizardrs -t 1`, `lizardrs -t 16`, `lizardrs --cache`, and Python `lizard` was verified with `cmp` / sorted row diff across all 5,458 functions.

### Rust, Python, duplicate detection, and incremental PR workloads

| Workload | `lizardrs` | Python `lizard` | Speedup |
| --- | ---: | ---: | ---: |
| Rust `lizardrs/src` (~1.2 MB) — cold `-t 16` | **7.1 ms** (27.5 MiB) | 493.8 ms (27.7 MiB) | **69.5x** |
| Rust `lizardrs/src` (~1.2 MB) — warm `--cache` | **2.4 ms** (6.1 MiB) | 493.8 ms (27.7 MiB) | **207.4x** |
| Python `../lizard/lizard_languages` — cold `-t 16` | **3.5 ms** (11.9 MiB) | 157.0 ms (26.1 MiB) | **44.5x** |
| Duplicate detection `-Eduplicate` (`crispy-doom/src`, 545 files) | **1.241 s** | 12.541 s | **10.1x** |
| Single-file incremental PR check (`net_packet.c`) vs full-repo Python | **0.5 ms** (5.9 MiB) | 1,993.0 ms (29.5 MiB) | **4,022x** |

## Optimization architecture

- **Parallel execution (`src/executor.rs`)**: zero-dependency POSIX `pthread` work-stealing pool with deterministic index-ordered results (avoids BLAZE's unsupported `std::thread::lifecycle::MIN` static).
- **Direct zero-allocation C/C++ path (`src/reader/clike.rs`, `src/reader/clike_rvalue.rs`)**: single-pass byte-table lexer streaming `&str` slices straight into `CppMachine` + `BorrowedReferenceClassifier` without materializing a `Vec<Token>`, sustaining ~1.4 GB/s cold on 16 cores.
- **Static condition dispatch (`src/analysis.rs`)**: 256-bit first-byte bitmask `ConditionSet` + stack-allocated lookup instead of per-token `BTreeSet<String>` probes.
- **Single-pass parallel I/O & dedup (`src/discovery.rs`, `src/analyzer.rs`)**: `d_type`-aware directory traversal, symlink-cycle detection via `(dev, ino)`, single read + FNV-1a hash per file inside worker threads, and `BuildHasherDefault<FnvHasher>` (BLAZE-safe).
- **128-bit rolling duplicate hashing (`src/extensions/duplicate.rs`)**: replaces `O(n * 31)` string concatenation with 128-bit rolling hashes + fast hash indexing.
- **Compact binary cache (`src/cache.rs`)**: single-file `LZRSCCH3` binary index with `(size, mtime_ns)` stat fast-path and zero-clone moves (`take_by_stat`) on clean hits.
- **Release LTO (`Cargo.toml`)**: `opt-level = 3`, `lto = "fat"`, `codegen-units = 1`.
