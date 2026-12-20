# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and releases use
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Per-project benchmark reports, SVG speedup and thread-scaling charts, and a
  documentation validation gate.

### Changed

- Real-world benchmark reports now read means, standard deviations, medians,
  minima, and maxima from hyperfine JSON summaries.

## [0.1.0] - 2026-12-20

### Added

- Zero-dependency Rust implementation of the `lizard 1.26.2` CLI, library
  facade, and optional C ABI (`ffi` feature).
- 35 language readers covering C/C++, Java, C#, Go, Rust, Python,
  JavaScript/TypeScript/TSX, Swift, Kotlin, Dart, PHP, Ruby, Lua, Perl, Zig,
  Scala, Groovy, Solidity, GDScript, TTCN-3, Objective-C, Erlang, Fortran,
  Structured Text, R, PL/SQL, COBOL, OCaml, F#, Gherkin, Twig, Vue, and Svelte.
- 21 stateless extensions, including duplicate detection, cognitive and
  Halstead metrics, nesting depth and nested structures, fan-in/fan-out,
  statement and goto counts, and comment/word tooling.
- Deterministic POSIX `pthread` worker pool, reusable worker scratch buffers,
  zero-copy source decoding, SWAR scanners, compact `TokenBuf` storage, and
  direct streaming paths for C/C++, Rust, and Ruby.
- Per-language thresholds and presets, TOML configuration and custom language
  rules, JSON and SARIF output, git-diff analysis, and a compact persistent
  cache.
- Pinned real-world benchmark suite with 108 upstream projects across 36
  language categories, plus benchmark scripts that compare against the original
  Python lizard implementation.
- CI, release, corpus validation, install, npm, Cargo Binstall, Homebrew,
  Scoop, and AUR packaging support.

### Verified

- `original_suite`: `6661/6661` captured upstream test vectors pass.
- Golden output parity against Python lizard across text, CSV, XML,
  Checkstyle, warnings, MSVS warnings, and timestamp-normalized HTML.
- All Cargo and FFI tests, layer-boundary checks, Clippy, rustfmt, and corpus
  pin validation pass.
