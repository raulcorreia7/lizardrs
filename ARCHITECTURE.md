# Migration architecture

## Goal and evidence boundary

Choose a Rust architecture that can finish the lizard 1.26.2 migration with deterministic, replaceable components and meaningful benchmarks. The reference is `../lizard`; the current Rust tree is an incremental implementation, not a parity claim.

Observed constraints:

- The original suite has 244 test modules and 3,495 test methods. Its stdlib run executed 3,147 tests in 5.842 s: 46 import errors require unavailable `pytest`, four tests skipped, and two existing `testFilesFilter` gitignore assertions failed.
- Reader dispatch, per-file analysis, and the extension registry exist; compatibility remains incremental. Text output must preserve the reference's streaming cross-file behavior.
- BLAZE 2026-10-27 rejects both `std::thread::scope` and `std::thread::spawn` through an unsupported writable `static MIN` in its standard library. Parallel execution must remain an explicit executor contract, not a silent fallback.
- The crate is std-only and validates with BLAZE. Hyperfine measures complete CLI processes; the library benchmark measures analysis separately.

Non-goals are a Python runtime dependency in the shipped crate, remote pushes, and pretending unsupported parallel execution succeeded.

## Design A — pure engine with injectable execution

```mermaid
flowchart LR
  CLI["CLI and flags"] --> Discovery["Discovery and decoding"]
  Discovery --> Executor["Executor contract"]
  Executor --> Engine["Pure analysis engine"]
  Engine --> Context["Per-file context"]
  Context --> Reader["Reader registry"]
  Context --> Extensions["Ordered extension chain"]
  Engine --> Model["Metrics model"]
  Model --> Output["Pure output renderers"]
  Output --> CLI
  Engine --> Bench["Benchmark runner"]
  Vectors["Original test vectors"] --> Engine
  Vectors --> Output
```

Each reader and extension operates on a per-file context. Discovery, execution, rendering, and benchmarking are separate adapters. Cross-file extensions have explicit row and final phases so text streaming and structured output can both match the reference.

## Design B — stateful reader and extension plugins

```mermaid
flowchart LR
  CLI["CLI and flags"] --> Registry["Reader plugin registry"]
  Registry --> Plugin["Stateful reader state machine"]
  Plugin --> Shared["Shared mutable context"]
  Shared --> Ext["Stateful extensions"]
  Ext --> Plugin
  Plugin --> Result["File results"]
  Result --> Renderer["Output renderers"]
```

This maximizes freedom for irregular language state machines and third-party plugins. It also makes worker isolation, deterministic extension ordering, and repeatable benchmarks harder because reader and extension lifetimes become part of the shared state.

## Design C — declarative rules with generated readers

```mermaid
flowchart LR
  Spec["Declarative language specifications"] --> Gen["Rule compiler and generator"]
  Gen --> Reader["Generated reader state machines"]
  Reader --> Engine["Shared analysis pipeline"]
  Engine --> Ext["Extension pipeline"]
  Ext --> Output["Output renderers"]
  Tests["Specification tests"] --> Spec
```

This favors consistency for regular languages and generated differential tests. Irregular readers still need escape hatches, and the generator becomes another compatibility surface to test and benchmark.

## Selection

| Design | Flexibility | Deterministic testing | Benchmarkability | Main risk |
| --- | --- | --- | --- | --- |
| A: pure engine | High: replaceable reader, executor, extension, and output contracts | High: pure functions and explicit vector format | High: inject executor and measure phases | Larger initial contract work |
| B: stateful plugins | High for extensions, lower for safe reuse | Medium-low: shared state complicates isolation | Medium: plugin setup can distort measurements | Cross-worker and ordering bugs |
| C: generated readers | Medium-high for regular languages | High for generated rules | Medium: generation and escape hatches add variance | Irregular-language escape hatches |

**Selected: Design A.** It matches the existing pure model/token/reader core, makes the original Python results usable as differential vectors, and lets the benchmark runner measure the same engine used by the CLI. Designs B and C remain useful patterns inside individual readers, but not as the crate-wide ownership model.

## Selected contracts

- `Reader`: immutable language metadata plus tokenization and structural analysis over a per-file `AnalysisContext`.
- `Extension`: ordered token/file hooks, declared output columns/defaults, and distinct cross-file row/final phases.
- `Executor`: ordered file analysis with a serial implementation now and a parallel implementation only when the toolchain supports it.
- `Output`: pure text/CSV/XML/HTML/Checkstyle rendering with explicit row-versus-final data where required.
- `CompatibilityVector`: filename, source, extension names, and canonical expected metrics captured from the original suite; Python-only internal tests receive direct Rust unit ports.
- `BenchmarkRunner`: accepts discovery, engine, executor, and output adapters, with separate discovery/analysis/render measurements.

## Migration and verification order

1. **Safety net:** preserve the original suite inventory and baseline; capture analyzer calls and canonical expected results without modifying the Python checkout. Track pytest-only cases separately until a project-local runner is approved.
2. **Contracts:** stabilize model, token, reader, extension, executor, and output interfaces before changing consumers. Keep each slice locally committed and reversible.
3. **Readers:** port by family using the captured original cases, then add direct Rust tests for tokenizer and state-machine internals that cannot be captured at the analyzer boundary.
4. **Extensions and outputs:** port cross-file semantics, duplicate detection, extension columns, discovery, diagnostics, and every renderer with exact golden comparisons.
5. **Execution and performance:** add ordered parallel execution only when BLAZE supports it; compare serial/parallel vectors and measure with hyperfine plus the library harness.
6. **Completion:** run the full original suite and additional malformed-input, determinism, and differential tests. Do not declare parity while any reader, extension, output, or executor case remains unsupported.

The immediate blockers are the missing pytest runner and BLAZE's thread implementation. They are recorded as limitations, not reasons to weaken the compatibility target.
