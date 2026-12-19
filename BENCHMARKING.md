# Benchmarking and profiling

All project builds and benchmark drivers use BLAZE. `hyperfine`, `perf`, and Valgrind are external measurement tools, not Rust dependencies.

## Reproduce

```sh
benches/golden.sh
RUNS=5 WARMUP=1 CORPUS=src benches/hyperfine.sh
ITERATIONS=5 WARMUP=1 benches/library.sh
MODE=perf CORPUS="$PWD/src" benches/profile.sh
MODE=stat CORPUS="$PWD/src" benches/profile.sh
MODE=callgrind CORPUS="$PWD/src" benches/profile.sh
```

The scripts use the existing sibling checkouts `../lizard` and `../crispy-doom`; they do not add submodules. Set `BLAZE`, `HYPERFINE`, `OUT`, or the shown environment variables to override defaults.

Building and running are separate phases: each script builds once with BLAZE, then executes the resulting binary directly. Benchmark loops do not invoke `blaze run`, so compilation and launcher startup are excluded from the reported measurements.

## Measurements

The checked-in results were produced with BLAZE debug builds, three measured iterations, and one warmup. They are a baseline, not a release-performance claim.

| Library corpus | Path | Files | Bytes | Mean wall ms | Median wall ms |
| --- | --- | ---: | ---: | ---: | ---: |
| small | `lizardrs/src` | 55 | 225,782 | 72.496 | 72.505 |
| medium | Python `lizard_core`, `lizard_languages`, `lizard_ext` | 141 | 884,652 | 213.787 | 213.227 |
| big | `crispy-doom/src` | 545 | 10,301,167 | 2837.767 | 2814.708 |

| CLI corpus | Command | Mean wall ms ± stddev | Peak RSS MiB |
| --- | --- | ---: | ---: |
| small | Rust | 79.6 ± 1.2 | 6.1 |
| small | Python reference | 123.5 ± 0.4 | 26.6 |

Exact values and per-run data are in `benches/results/library-*.csv` and `benches/results/cli.csv`; `cli.json` contains individual hyperfine runs and `cli.md` contains the primary-metric Markdown table.

## Metric contract

- Hyperfine CLI runs select `time_wall_clock:ms,memory_peak_resident:MiB`. CSV contains mean, sample standard deviation, median, minimum, and maximum for both selected metrics. JSON contains each run in base units. Markdown contains only the first metric, wall time.
- The CLI script uses `--shell=bash` so each complete command is unambiguous. Its wall time therefore includes shell startup as well as analyzer startup and analysis. Peak RSS is the largest per-process peak, not a sum of a process tree.
- The library driver measures repeated analysis after one discovery pass. `discovery_ms` and optional CSV `render_ms` are separate fields; they are not hidden inside the analysis samples. Its CSV uses the same wall-time statistic names and millisecond unit, with corpus counts appended.
- Library standard deviation is the sample standard deviation (`n - 1`); it is empty for one sample. No memory or hardware-counter metric is claimed by the library driver.

## Profiling and limitations

`MODE=perf` writes `perf.data` and a text report; `MODE=stat` writes cycles/instructions counters; `MODE=callgrind` writes Callgrind output and an annotated report. Linux perf may require permission or `perf_event_paranoid` adjustment. On this host, `perf stat` and `perf record/report` succeeded. Valgrind 3.25.1 failed before program start on the BLAZE binary with an unrecognized EVEX instruction in the ELF loader; `--emit=precompiled` did not change that loader failure. Use a Valgrind version with EVEX support for Callgrind, and do not interpret wall time from it.

Current analysis is serial. `-t 1` is supported; `-t > 1` returns an explicit error because BLAZE 2026-10-27 cannot compile its `std::thread::{scope,spawn}` path: `library/std/src/thread/lifecycle.rs` reaches an unsupported writable `static MIN`. There is no silent serial fallback. See `DESIGN.md` for the parity boundary.
