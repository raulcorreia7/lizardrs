# Architecture

`lizardrs` uses a five-layer acyclic architecture (**Refined Architecture 5**: deep-layered hybrid kernel with reusable `TokenBuf`, stateless extensions, portable 64-bit SWAR scanners, direct streaming paths for C/C++/Rust/Ruby, deterministic POSIX `pthread` execution, and an optional feature-gated C ABI). The architecture delivers 100% `lizard 1.26.2` parity on the captured oracle suite (`6,661 / 6,661` original vectors plus byte-exact CLI goldens), zero third-party dependencies, dual BLAZE and Cargo compatibility, and low cold resource usage across all 35 supported readers.

## Architectural comparison (five candidate designs)

Five candidate architectures were evaluated against the live codebase, empirical cold profiles across C, C++, Rust, Python, TypeScript, and Ruby corpora, BLAZE 2026-10-27 nightly JIT constraints, and Ousterhout's shallow-interface / deep-module principles.

Weights: cold resource ceiling across all languages (20%), strict modularity and layer boundaries (15%), shallow interfaces with deep implementations (15%), BLAZE + zero-dependency + 6,661-vector parity safety (15%), clean public API/ABI (10%), function and argument cleanliness (10%), extensibility (10%), and testability/benchmarkability (5%).

| Criterion (weight) | Arch 1: Layered + `Cow` | Arch 2: Tokenless Event Bus | Arch 3: Hexagonal Microkernel | Arch 4: Columnar SoA / ECS | Arch 5: Hybrid Kernel (initial) | **Refined Arch 5 (selected)** |
| --- | :---: | :---: | :---: | :---: | :---: | :---: |
| Modularity and layer boundaries (15%) | 7.5 | 7.5 | 8.5 | 6.5 | 7.5 | **9.5** |
| Shallow interfaces / deep modules (15%) | 7.0 | 6.5 | 6.0 | 5.5 | 8.5 | **9.0** |
| Clean public API and ABI (10%) | 7.5 | 7.0 | 8.5 | 4.5 | 8.0 | **9.0** |
| Function and argument cleanliness (10%) | 7.5 | 6.0 | 7.0 | 5.5 | 8.5 | **9.0** |
| Extensibility and modifiability (10%) | 7.5 | 5.5 | 9.0 | 5.0 | 8.5 | **9.0** |
| Cold resource ceiling across all languages (20%) | 5.0 | 9.0 | 3.5 | 8.5 | 9.0 | **9.5** |
| BLAZE + zero-dep + 6,661 parity safety (15%) | 8.0 | 2.0 | 7.5 | 4.0 | 5.5 | **9.0** |
| Testability and benchmarkability (5%) | 7.5 | 6.0 | 9.0 | 5.5 | 8.5 | **9.0** |
| **Weighted score (of 10.00)** | **7.00** | **6.35** | **6.90** | **5.88** | **7.95** | **9.18** |

### Why alternatives were rejected

- **Architecture 1 (Layered + `Cow<'a, str>`):** fails on readers that pre-normalize or flatten source buffers into local `String` values (Rust nested comment flattening, Python line splicing, COBOL area stripping, Groovy), forcing owned clones back into hot paths. `Token<'a>` remains non-`Copy` (~56 B inline) and propagates `'a` lifetimes across every reader and extension while preventing safe cross-file buffer reuse.
- **Architecture 2 (Tokenless Push/Pull Event Bus):** incompatible with unbounded lookahead and speculative rollback proven necessary by the 6,661-vector parity suite (JSX speculative element rollback, JS/TS arrow parameter lookahead, Ruby heredoc/delimiter lookahead, and 7 extensions requiring materialized per-function or cross-file token slices).
- **Architecture 3 (Hexagonal Ports-and-Adapters Microkernel):** introduces pass-through adapter boilerplate without addressing the core cold memory and CPU bottlenecks (per-token heap allocations, multi-clone output paths, and non-`dyn`-compatible generic ports).
- **Architecture 4 (Columnar SoA / ECS):** packing full corpus source bytes into a contiguous `SourceArena` increases peak RSS on large repositories, complicates owned library ergonomics and synthetic `*global*` rows, and fights dynamic heterogeneous extension metrics.
- **Refinements applied to Architecture 5:**
  1. Replace runtime `std::arch` SIMD detection (BLAZE JIT hazard via stdlib static caches) with 100% safe, portable 64-bit SWAR scanners in `src/lex/scan.rs`.
  2. Split Domain (`L2`) into ordered sub-layers `L2a context -> L2b ext / L2c lang` using a narrow `TokenHook` boundary, removing the `AnalysisContext <-> Extension` compile cycle.
  3. Move `CustomLanguageRule` data to `L0 core::config` and its execution engine to `L2 domain::lang::custom`, keeping `L0` dependency-free.
  4. Make all 21 extensions stateless (`Send + Sync`, zero cross-run `Mutex`, zero `println!`, zero `fs::write`), returning typed `ExtensionArtifact` values on `ScanReport`.
  5. Pack `LexToken` into an exact 16-byte `Copy` struct referencing either source spans or a worker-reusable `TokenBuf` sidecar pool, with 1-based interpolation table indices supporting recursive template nesting.
  6. Feature-gate the C ABI (`ffi` feature) using Rust 2024 `#[unsafe(no_mangle)]` and `panic::catch_unwind` over an opaque `LizardEngine` handle.
  7. Add extension-free direct streaming analyzers for C/C++ (`clike/reader.rs`), Rust (`systems/rust.rs`), and Ruby (`lex/ruby_buf.rs` + `script/ruby_machine.rs`), plus a zero-copy worker `SourceBuffer` and compact SWAR scanners (`lex/scan.rs`).
  8. Benchmark against 108 pinned upstream projects covering at least three distinct real-world projects for each of the 36 corpus language categories (see `docs/CORPORA.md`).

## Strict five-layer architecture

Layer boundaries are enforced automatically by `tests/layer_boundaries.rs`. Every internal import flows strictly downward.

```mermaid
flowchart TB
  L4["L4 surface: cli | output (Renderer, 9 formats) | bench | ffi (optional)"]
  L3["L3 runtime: engine | pipeline (WorkerScratch) | discovery | executor | cache | git_diff"]
  L2B["L2b domain::ext (21 stateless extensions)"]
  L2C["L2c domain::lang (35 languages + custom rules)"]
  L2A["L2a domain::context (AnalysisContext, ConditionSet, TokenHook)"]
  L1["L1 lex: TokenBuf (16B Copy LexToken), 64-bit SWAR scan, family lexers"]
  L0["L0 core: model (FileInfo, FunctionInfo, MetricValue) | config | token_meta | error"]

  L4 --> L3
  L4 --> L0
  L3 --> L2B
  L3 --> L2C
  L3 --> L2A
  L3 --> L1
  L3 --> L0
  L2B --> L2A
  L2B --> L1
  L2B --> L0
  L2C --> L2A
  L2C --> L1
  L2C --> L0
  L2A --> L1
  L2A --> L0
  L1 --> L0
```

### Layer dependency matrix

| Layer | Directory | Allowed internal `crate::` imports | Forbidden internal imports |
| --- | --- | --- | --- |
| **L0** | `src/core/` | `core` only (`std` only) | `lex`, `domain`, `runtime`, `surface` |
| **L1** | `src/lex/` | `core`, `lex` | `domain`, `runtime`, `surface` |
| **L2a** | `src/domain/context.rs` | `core`, `lex` | `domain::ext`, `domain::lang`, `runtime`, `surface` |
| **L2b** | `src/domain/ext/` | `core`, `lex`, `domain::context`, `domain::ext` | `domain::lang`, `runtime`, `surface` |
| **L2c** | `src/domain/lang/` | `core`, `lex`, `domain::context`, `domain::lang` | `domain::ext`, `runtime`, `surface` |
| **L3** | `src/runtime/` | `core`, `lex`, `domain`, `runtime` | `surface` |
| **L4** | `src/surface/` | `core`, `domain`, `runtime`, `surface::output` | `lex` internals, `domain::lang` internals, lateral `cli`/`bench`/`ffi` imports |

## Public API and extensibility contracts

`src/lib.rs` exposes a shallow public facade (~20 core symbols) while keeping internal lexers, language state machines, and extension implementations private:

- **Core data and config (`L0`):** `FileInfo`, `FunctionInfo`, `MetricValue`, `ProjectConfig`, `ThresholdPreset`, `LanguageThresholds`, `CustomLanguageRule`, `CustomBlockStyle`, `LizardError`, `VERSION`.
- **Extensibility ports (`L2` & `L3`):**
  - `Language` / `ReaderSpec` + declarative `CustomLanguageRule` (TOML) for adding languages.
  - `Extension` + `Column` + `ExtensionArtifact` for stateless per-file and cross-file metric plugins.
  - `Executor` (`SerialExecutor`, `ParallelExecutor`, `available_parallelism`) for deterministic scheduling.
  - `CacheStore` (`BinaryPackCache`) for content-addressed incremental caching.
- **Unified runtime (`L3`):** `Engine`, `EngineBuilder`, `ScanRequest`, `ScanReport`, `GitDiffSelection`.
- **Reporting and C ABI (`L4`):** `ReportFormat`, `ReportOptions`, `OutputScheme`, `RenderedReport`, `Renderer`, `output::render`, plus optional `#[cfg(feature = "ffi")] pub mod ffi`.

## Toolchain and execution invariants

- **Zero dependencies:** `[dependencies]` in `Cargo.toml` is empty; argument parsing, TOML parsing, glob/gitignore matching, SWAR scanning, hashing, XML/CSV/JSON/SARIF/HTML rendering, binary caching, and POSIX thread pooling use only `std` and POSIX libc symbols on Unix.
- **BLAZE 2026-10-27 compatibility:** parallel execution uses POSIX `pthread_create`/`pthread_join` with explicit stack sizing (avoiding `std::thread`'s unsupported `static MIN`), hashing uses deterministic `FnvHasher`/`IdentityHasher` (avoiding `RandomState`), git diff uses POSIX `popen` (avoiding `pidfd` spawn statics), and byte scanning uses portable 64-bit SWAR (avoiding `std::arch` static feature caches).
- **Deterministic output:** `-t 1` and `-t N` produce byte-for-byte identical output across all formats and extensions because files are analyzed into index-ordered slots and all extension outputs are returned as structured `ExtensionArtifact` values rather than interleaved side effects.
