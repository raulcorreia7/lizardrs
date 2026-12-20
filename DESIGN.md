# lizardrs design

## Goal and compatibility boundary

`lizardrs` is a zero-dependency Rust reimplementation and extension of
[lizard 1.26.2](https://github.com/terryyin/lizard). It preserves the reference command-line surface,
language registry, token metrics, function identity, extensions, report
formats, warnings, and exit statuses while adding deterministic multi-threaded
execution, incremental caching, JSON/SARIF output, git-diff filtering,
per-language presets, and a small public library/FFI facade.

The compatibility gates are:

- **Captured vector parity:** `cargo run --release --bin original_suite` currently
  reports `vectors=6661 passed=6661 failed=0 unsupported=0 parse_errors=0`
  against the captured upstream Python lizard vectors (including the reference
  extension fixtures).
- **Golden output parity:** `benches/golden.sh` compares byte-for-byte text,
  warnings, MSVS warnings, CSV, XML, Checkstyle, and timestamp-normalized HTML
  output against the reference Python implementation.
- **Architectural parity boundary:** `tests/layer_boundaries.rs` enforces the
  downward-only L0→L4 import graph described in [ARCHITECTURE.md](ARCHITECTURE.md).

`benches/golden.sh` and the captured vectors cover the compatibility contract.
The multi-language corpora in `benches/corpora.toml` are an additional
real-world benchmark and regression suite; `python3 benches/realworld.py --parity`
provides an explicit per-corpus CSV parity gate for auditing parser behavior on
third-party projects.

## Layer and module layout

```text
src/
  core/                 L0  model, config, token metadata, errors
  lex/                  L1  token types, family lexers, SWAR scanners, TokenBuf
    buf.rs                 16-byte Copy LexToken + reusable TokenBuf
    scan.rs                SWAR byte search/count, word hash, SourceBuffer
    token.rs               generic tokenizer and token options
    clike.rs, script.rs, js.rs, tsx.rs, template.rs, ruby.rs, ruby_buf.rs
  domain/               L2
    context.rs              AnalysisContext, ConditionSet, TokenHook
    ext/                    21 stateless extensions + ExtensionArtifact
    lang/                   35 ReaderSpec readers + custom TOML rules
      clike/                C/C++ (direct path), Java, C#, Go, Swift, Kotlin, Dart, Zig…
      js/                   JavaScript/TypeScript/JSX/TSX/Vue/Svelte state machines
      script/               Python, PHP, Ruby (TokenBuf direct path), Lua, Perl, Twig, Gherkin…
      systems/              Rust (direct path), Scala, Groovy
      legacy/               Fortran, COBOL, Erlang, OCaml, F#, PL/SQL, TTCN-3, ST…
  runtime/              L3  discovery, pipeline, pthread executor, engine, cache, git diff
  surface/              L4  CLI, benchmark driver, output renderers, optional C ABI
```

Every module only imports from the layers below it. `L2a context` defines the
narrow `TokenHook` and `Extension` contracts, avoiding a compile cycle between
extensions and language readers. The public crate facade in `src/lib.rs`
exposes the useful configuration, model, runtime, and extension traits without
leaking lexer internals.

## Analysis data flow

1. **Discovery (`runtime/discovery.rs`)**
   - Recursively finds supported files, checking language filters and exclusion
     patterns before allocation-heavy work.
   - Applies the first discovered `.gitignore` using the same `*`/`?` matching
     and negation semantics as the reference.
   - Tracks symlink cycles by `(dev, ino)` only after a symlink is encountered,
     avoiding `stat` calls on ordinary directory trees.
   - Deduplicates content-identical files with `word_hash64`, preserving the
     first path in deterministic path order.
2. **Reading and decoding (`lex/scan.rs`)**
   - `SourceBuffer` is a reusable per-worker buffer. Valid UTF-8 without BOM or
     CR is borrowed directly as `&str`; BOM, CRLF/bare CR, and invalid UTF-8
     follow the reference normalization/decoding rules without per-file
     allocations on the common path.
   - Oversized buffers are trimmed after unusually large files to bound resident
     memory across worker threads.
3. **Tokenization and structural analysis**
   - `ReaderSpec` owns extensions, language aliases, condition keywords, and
     tokenizer/analyzer entrypoints.
   - When no extensions need a materialized token stream, a reader may provide
     a direct streaming path (`analyze_direct`). C/C++, Rust, and Ruby use
     dedicated direct paths; other readers also have token-level fast handlers
     for the common non-extension path.
   - When extensions are loaded, the reference-compatible token stream path is
     used, including `preprocess_tokens` hooks and recorded `SourceToken`
     streams when an extension calls `needs_tokens()`.
   - The C/C++ direct path streams byte slices straight from the source into
     the C++ state machine and borrowed-reference classifier. Ruby has a
     zero-per-token-`String` `TokenBuf` lexer and state machine. Rust uses a
     single-pass byte scanner shared by its tokenizer and direct analyzer.
4. **Context accounting (`domain/context.rs`)**
   - `AnalysisContext` owns line tracking, NLOC, token counts, condition
     counting, function/nesting stacks, forgiveness directives, and optional
     recorded tokens.
   - `ConditionSet` precomputes 256-bit first-byte masks for O(1) rejection of
     non-condition tokens before comparing static/extension conditions.
   - Token processing is ordered: reader preconditioning, extension hooks with
     `ordering_index() < 5`, core accounting, extension hooks >= 5, and final
     extension hooks (`end_file`, `process_file`).
5. **Cross-file finalization (`runtime/pipeline.rs`)**
   - Per-file results are collected in deterministic input index order.
   - Extensions that need cross-file data run once during an ordered finalize
     pass. Extensions return typed `ExtensionArtifact` values for duplicate
     detection, boolean counts, word counts, and comment dumps instead of
     writing files or printing from workers.
6. **Rendering (`surface/output/`)**
   - Renderers are pure functions over `FileInfo`/`ScanReport` and
     `ReportOptions`: text, CSV, XML, Checkstyle, HTML, JSON, and SARIF.
   - HTML receives a clock value so tests can fix timestamps; produced markup is
     deterministic apart from that timestamp.

## Parallelism and reusable worker state

`runtime/executor.rs` implements a deterministic indexed executor. On Unix it
uses POSIX `pthread_create`/`pthread_join` with explicit stack sizing; this
avoids BLAZE 2026-10-27's unsupported `std::thread::lifecycle::MIN` static while
retaining real parallel workers. Results are written into per-index cells and
returned in input order, never completion order.

`execute_indexed_with_scratch` creates one `WorkerScratch` per worker:
`SourceBuffer` for file bytes and `TokenBuf` for compact tokens/pooled text.
Workers reuse these buffers across files; there is no shared mutable analyzer
state. Threads default to the configured value and are capped at work-item
count. Single-item workloads stay on the calling thread.

The cache path (`runtime/cache.rs`) uses a compact deterministic binary index
with a `(size, mtime_ns)` stat fast path and content hashes for collision
safety. Cache hits return ordered `FileInfo` slots; misses are computed in
parallel and inserted once.

## Lexical fast paths and memory model

- `lex/buf.rs` defines `LexToken` as an exact 16-byte `#[repr(C)]` value token
  referencing either source spans or a synthetic `TokenBuf::pool`, plus nested
  interpolation ranges. Ruby's direct lexer uses this arena; `TokenBuf` is
  reusable across files.
- `lex/scan.rs` uses portable 64-bit SWAR (chunks of 8/16 bytes, no `std::arch`
  caches) for newline/byte scans, comment terminator scans, and content hashes.
- C/C++ comment and identifier scans avoid `String` allocation per token.
- JavaScript/TypeScript ownership conversions move owned tokens into the
  state machine instead of cloning every token; the extension-free common path
  calls direct context accounting without constructing temporary `Token`
  values.
- Ruby's `ruby_buf.rs`/`ruby_machine.rs` port preserves reference heredoc,
  regex, interpolation, endless-method, and RSpec semantics while eliminating
  per-token `String` allocations on the extension-free path.
- Rust's `rust.rs` has one scanning implementation shared by the tokenizing
  and direct paths so lexical rules cannot drift between modes.

These choices keep the hot path cache-friendly and keep the peak RSS near the
size of the worker buffers plus output structs. The implementation deliberately
remains zero-dependency: no allocator replacement, regex engine, parser
generator, or CLI crate is required.

## Extensibility contracts

- **Built-in/custom languages:** implement `Language` and attach it through
  `EngineBuilder::with_language`, or declare a declarative
  `CustomLanguageRule` in TOML (`extensions`, `language_names`, comments,
  strings, and conditions). The runtime does not match on language names for
  extension behavior.
- **Extensions:** implement `Extension` (`Send + Sync`) with optional
  `columns`, `preprocess_tokens`, `process_token`, `start_file`, `end_file`,
  `needs_tokens`, `process_file`, and `cross_file`. Stateless registration plus
  explicit per-call context makes parallel runs deterministic and prevents
  forgotten global state.
- **Output:** `Renderer`/`render_report` consume typed results; adding a format
  does not alter discovery or analysis.
- **Execution/cache:** `Executor` and `CacheStore` are traits with standard
  implementations for serial execution, threaded execution, and binary pack
  caching.

## Validation and tooling

`just check` runs formatting, Clippy (default and `ffi`), all Cargo test
targets, FFI tests, layer-boundary enforcement, and the captured parity suite.
`just golden` compares report output with Python lizard. `just check-corpora`
validates that the benchmark manifest has at least three distinct upstream
projects for every language category and that every revision is pinned;
`just verify-corpora` additionally verifies fetched clones. The benchmark
drivers and corpora are documented in [BENCHMARKING.md](BENCHMARKING.md) and
[docs/CORPORA.md](docs/CORPORA.md).
