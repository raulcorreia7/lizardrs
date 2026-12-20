# Benchmark and profiling tool review

Reviewed on 2026-12-19 for this crate's actual needs: end-to-end CLI comparison, reusable library measurements, and optional CPU/instruction profiles. This is a scoped review, not a claim that every Rust benchmarking package was evaluated.

| Tool or package | Primary evidence | Decision |
| --- | --- | --- |
| hyperfine 2.0.0 | [README metrics/export section](https://github.com/sharkdp/hyperfine?tab=readme-ov-file) and installed `--help` | Used for CLI wall time and peak RSS, with CSV, JSON, and Markdown exports. |
| Criterion.rs | [Getting started](https://criterion.rs/book/getting_started.html) and [methodology/CI caveats](https://criterion.rs/book/faq.html) | Not added: it is a Cargo `cargo bench` wall-time harness, while this project validates through BLAZE and keeps dependencies at zero. |
| Divan | [crate documentation](https://docs.rs/divan/latest/divan/index.html) | Not added for the same BLAZE/`cargo bench` integration reason. |
| iai-callgrind | [crate documentation](https://docs.rs/iai-callgrind/latest/iai_callgrind/) | Not used: the documentation marks it end-of-life and names `gungraun` as successor. |
| gungraun | [guide introduction](https://gungraun.github.io/gungraun/latest/html/intro.html) | Relevant for precise instruction counts and Valgrind/perf profiles, but its harness expects `cargo bench`; external Valgrind is used instead of adding it now. |
| pprof | [crate documentation](https://docs.rs/crate/pprof/latest) | Not added: sampling/flamegraph support duplicates the installed `perf` path, and the latest documentation fetch was unavailable. |
| Linux perf | [record](https://man7.org/linux/man-pages/man1/perf-record.1.html), [report](https://man7.org/linux/man-pages/man1/perf-report.1.html), and [stat](https://man7.org/linux/man-pages/man1/perf-stat.1.html) manuals | Used optionally through `benches/profile.sh`; installed version 7.3.9. Counter availability depends on system permissions. |
| Valgrind Callgrind | [Callgrind manual](https://valgrind.org/docs/manual/cl-manual.html) | Used optionally for call-graph/cache/branch profiles; installed version 3.25.1. It is not a wall-time benchmark. |
| Rayon | [parallel iterator documentation](https://docs.rs/rayon/latest/rayon/) | Not added. It would not repair BLAZE's standard-thread compiler failure and would violate the zero-dependency target. |

The selected split is deliberate: hyperfine measures complete CLI processes; the std-only `lizardrs-bench` driver measures library analysis without process startup. Hardware counters belong to `perf stat` or a future supported profiling harness, not to the wall-time CSV.

## Real-world corpus selection

The corpus manifest in `benches/corpora.toml` selects 108 established upstream
projects across 36 language categories, with at least three distinct projects
per category. Revisions are pinned in `benches/corpora.lock` (shallow fetch by
exact commit SHA), and `benches/corpora.py check` enforces coverage and pin
integrity in CI. No project is copied from a local user checkout; every entry is
an upstream GitHub open-source repository fetched on demand into the gitignored
`benches/corpora/` directory. See [docs/CORPORA.md](../docs/CORPORA.md) for the
catalogue and fetch/benchmark commands.
