# lizardrs design

## Goal and compatibility boundary

The reference is `../lizard` (Python lizard 1.26.2). The target is full CLI and analysis parity: the same readers, metrics, extensions, discovery controls, reports, thresholds, diagnostics, and exit statuses. The current Rust tree is an incremental, committed prototype; it is not a compatibility claim. Each implementation slice must be checked against the reference before it is called supported.

There are two compatibility dimensions:

- **Semantic parity:** file/function metrics, names and locations, duplicate blocks and rates, extension values, warnings, and exit codes.
- **Presentation parity:** report structure and escaping. Text, CSV, XML, and Checkstyle are golden-tested byte-for-byte for fixed inputs. HTML is compared after normalizing its injected timestamp; its embedded template and browser assets remain reference-compatible.

Rust deliberately makes analysis and structured-report ordering deterministic. The reference's parallel result order is unspecified, so golden comparisons canonicalize file order only for that case; single-threaded fixtures pin the Rust order.

## Readers and language registry

The registry is ordered and contains one `ReaderSpec` per reference reader. Filename matching is case-insensitive, as in the reference. Language selection uses the declared aliases, including case-sensitive names such as `GDScript` and `R`. An unknown filename falls back to the C-like reader; an explicitly selected language filters readers by alias.

| Reader | Language aliases | Filename extensions |
| --- | --- | --- |
| C/C++ | `cpp`, `c` | `c cpp cc cxx h hh hpp` |
| Java | `java` | `java` |
| C# | `csharp` | `cs` |
| JavaScript | `javascript`, `js` | `js cjs mjs` |
| Python | `python` | `py` |
| Objective-C | `objectivec`, `objective-c`, `objc` | `m mm` |
| TTCN-3 | `ttcn`, `ttcn3` | `ttcn ttcnpp` |
| Ruby | `ruby` | `rb` |
| PHP | `php` | `php` |
| Swift | `swift` | `swift` |
| Scala | `scala` | `scala` |
| Groovy | `groovy` | `groovy gvy gy gsh gradle` |
| GDScript | `GDScript` | `gd` |
| Go | `go` | `go` |
| Lua | `lua` | `lua` |
| Rust | `rust` | `rs` |
| TypeScript | `typescript`, `ts` | `ts` |
| Fortran | `fortran` | `f70 f90 f95 f03 f08 f for ftn fpp` |
| Kotlin | `kotlin` | `kt kts` |
| Solidity | `solidity` | `sol` |
| Erlang | `erlang` | `erl hrl es escript` |
| Zig | `zig` | `zig` |
| TSX/JSX | `tsx`, `jsx` | `tsx jsx` |
| Vue | `vue`, `vuejs` | `vue` |
| Svelte | `svelte` | `svelte` |
| Perl | `perl` | `pl pm` |
| Structured Text | `st` | `st` |
| R | `r`, `R` | `r R` |
| PL/SQL | `plsql`, `pl/sql` | `sql pks pkb pls plb pck` |
| COBOL | `cobol` | `cbl cob cobol` |
| Dart | `dart` | `dart` |
| OCaml | `ocaml` | `ml` |
| F# | `fsharp` | `fs fsx` |
| Gherkin | `gherkin` | `feature` |
| Twig | `twig` | `twig` |

Readers own language-specific lexical rules and structural state machines. Shared C-like, script, delimiter, and lookahead helpers are reusable, but a reader never inherits another reader's function-recognition rules accidentally. Vue, Svelte, TSX, and JSX compose the JavaScript/TypeScript machinery with their own markup scanners.

`ReaderSpec::tokenize_with_filename` is the optional filename-aware lexical hook, and `conditions_case_insensitive` declares the reader's condition-matching policy. These policies belong to each reader; the analyzer does not dispatch on language aliases.

## Tokens, metrics, and analysis

`Token` preserves source text and carries a kind plus metadata needed by readers and extensions (`member_name`, optional/ignored condition, indentation, spacing, and source line). Tokenization is lazy where practical. File input removes a UTF-8 BOM, uses universal newlines, and ignores invalid UTF-8 bytes like the reference's `auto_read`; malformed input must terminate without a panic or hang.

The analysis pipeline is an ordered processor chain with the reader as its final consumer:

1. Reader-specific tokenization and preprocessing.
2. Extension preprocessing hooks in explicit `ordering_index` order.
3. Comment removal, `#lizard` directives, and generated-code cutoff.
4. Line/NLOC accounting, code-token counting, and CCN condition counting.
5. Reader structural analysis and the remaining extension hooks.
6. Per-file defaults, then ordered cross-file extension aggregation.

Core metrics are:

- **NLOC:** nonblank, non-comment lines; file and current-function totals are updated together.
- **Tokens:** code tokens after comment/whitespace preprocessing; newlines update line state but are not code tokens.
- **CCN:** starts at 1 for each function; each applicable control-flow keyword, logical operator, case label, or ternary operator adds one, excluding member names and reader-marked optional tokens. Each reader declares its condition categories.
- **Function identity:** qualified name, long signature, start/end lines, length (`end - start + 1`), parameters, nesting level, and nested-function flag.
- **Parameters:** explicit reader-provided names take precedence; otherwise formal slots are counted, including empty binding patterns such as `{}`, `[]`, and `()`.
- **Aggregation:** per-file CCN/NLOC/token totals and averages, plus whole-run function and warning totals. The global pseudo-function is emitted only when the `outside` extension requests it.

`FileInfoBuilder` owns nesting, namespaces, pending declarations, forgiveness state, and function finalization. It has no filesystem, CLI, or output responsibilities.

## Module and replacement contracts

```text
src/
  main.rs                 process exit only
  lib.rs                  public library facade
  cli/                    typed arguments, defaults, validation, exit policy
  model.rs                FunctionInfo, FileInformation, AllResult, MetricValue
  token.rs                Token and lexical primitives
  analysis/               pipeline, FileInfoBuilder, core counters
  discovery.rs            path walking, filters, decoding, content dedupe
  reader/                 registry plus one module per language/family
  extension/              trait, registry, built-in extensions, duplicates
  output/                 schema and text/XML/CSV/HTML/Checkstyle renderers
```

The public contracts are small and replaceable:

- `Reader`: immutable language metadata plus `tokenize` and `analyze` operations over a `TokenStream` and `AnalysisContext`.
- `Analyzer`: `analyze_source(filename, source, reader, extensions) -> Result<FileInformation, AnalysisError>`; no CLI or output state.
- `Extension`: `Send + Sync`; token preprocessing/processing, per-file finalization, optional cross-file aggregation, output columns, and optional final report side effects. Extension instances must not share per-file mutable state across workers.
- `Output`: `render(&AllResult, &ReportOptions, &OutputScheme) -> Result<Report, OutputError>`; rendering is pure and returns bytes/text plus warning information separately from I/O.
- `Discovery`: returns an ordered file list and typed source-read errors; filtering and ignore matching are separate from analysis.

The crate has no third-party dependencies. Argument parsing, lexing, glob/gitignore matching, hashing, XML/CSV escaping, and the embedded HTML template are implemented with `std`; this avoids a dependency-driven compatibility fork.

## CLI, thresholds, outputs, and errors

The parser accepts the reference options and their attached or separate values:

```text
-h --help --version
-l --languages  -V --verbose  -C --CCN  -f --input_file  -o --output_file
-L --length  -a --arguments  -w --warnings_only  --warning-msvs
--warnings-to-stderr  --compact  -i --ignore_warnings  -x --exclude
--no-gitignore  -t --working_threads  -X --xml  --csv  -H --html
-m --modified  --checkstyle  -E --extension  -s --sort  -T --Threshold  -W --whitelist
```

Extension options are registered only when their extension is loaded: `-N/--ND` (default 7), `--NS` (default 3), and `--CogC` (default 15). Core defaults are CCN 15, length 1000, parameters 100, and NLOC 1,000,000. `-T field=value` and `-s field` accept core and extension metric columns; unknown fields are usage errors. `-m` and `--modified` select modified CCN behavior.

| Output | Selection | Contract |
| --- | --- | --- |
| Text | default | Function table, per-file summary, warnings, totals; `verbose` uses long names |
| Clang/MSVS warnings | `-w`, `--warning-msvs` | Warning-only diagnostics in the reference formats |
| XML | `-X`, `--xml`, `.xml` | cppncss function/file measures and averages |
| CSV | `--csv`, `.csv` | Function rows, optional verbose header, quoted fields, extension columns |
| HTML | `-H`, `--html`, `.html` | Embedded interactive report with threshold highlighting |
| Checkstyle | `--checkstyle`, `.checkstyle.xml` | Checkstyle 4.3 XML, one informational error per function |

`-o` infers a format from its suffix when no explicit format was selected; a conflicting explicit format emits the reference warning, while `.checkstyle.xml` always selects Checkstyle. `--warnings-to-stderr` moves text warnings without changing structured output. Text, warning-only, and HTML printers return a warning count; XML, CSV, Checkstyle, and silent-extension output return zero. `-i N` exits 1 only when that returned count is greater than `N`; negative `N` ignores all warnings. Usage, unknown extension/field, and output-open failures exit 2. Source read/decode errors produce a diagnostic and an empty file result; parser failures are contained per file with the filename, never a process panic.

Discovery preserves explicit input order and sorts directory results by normalized relative path. Exclusion patterns use the reference `*`/`?` semantics. The first `.gitignore` found in the input paths is applied relative to its base directory when enabled, including negation and directory patterns; `--no-gitignore` disables it. Content-identical discovered files are deduplicated by a stable hash, with the first path retained. Explicit file arguments retain reference behavior and are not silently discarded by directory filters.

## Extensions and duplicate detection

The `-E` registry target includes every reference `lizard_<name>` module; names are case-insensitive and unknown names fail explicitly. Implemented entries are `modified`, `boolcount`, `cognitive`, `complextags`, `cpre`, `dependencycount`, `dumpcomments`, `duplicated_param_list`, `duplicate`, `exitcount`, `gotocount`, `halstead`, `ignoreassert`, `io`, `mccabe`, `nd`, `nonstrict`, `outside`, `ns`, `statementcount`, and `wordcount`; their compatibility remains incremental rather than a parity claim.

Text output preserves the reference's streaming cross-file behavior: function rows use the row snapshot at the point a file is yielded, while summaries and warnings use the fully reduced result. Structured outputs consume the fully reduced result.

| Extension | Purpose / compatibility fields |
| --- | --- |
| `boolcount` | Boolean/operator counts and final rate |
| `cognitive` | `cognitive_complexity`, `--CogC` |
| `complextags` | Condition keywords and source lines |
| `cpre` | C preprocessor branch filtering, earliest ordering |
| `dependencycount` | `dependency_count` |
| `dumpcomments` | Comment dump; suppresses other normal output |
| `duplicate` | Cross-file normalized-token duplicate blocks and rates |
| `duplicated_param_list` | Parameter-list duplicate fields |
| `exitcount` | `exit_count` |
| `gotocount` | `goto_count` |
| `halstead` | Halstead volume/difficulty/effort fields |
| `ignoreassert` | Suppress conditions inside assertions |
| `io` | `fan_in`, `fan_out`, `general_fan_out` |
| `mccabe` | McCabe switch/case complexity behavior |
| `modified` | Modified switch/case and Python match complexity |
| `nd` | `max_nesting_depth`, `-N/--ND` |
| `nonstrict` | Reference logical-operator condition policy |
| `ns` | `max_nested_structures`, `--NS` |
| `outside` | Emit the global pseudo-function |
| `statementcount` | `statement_count` where supported |
| `wordcount` | Identifier counts and `codecloud.html` finalization |

Duplicate detection ports the reference's scope-aware identifier/constant normalization, 31-token sample window, cross-file sequence matching, merged covered ranges, and duplicate/unique rates. It retains compact per-file token records rather than source copies. Cross-file extensions run only after all per-file results are available, in deterministic input order.

## Performance and determinism

Tokenization and processor chaining use iterators with bounded reader lookahead; source files are read one at a time. Current analysis is serial. `-t 1` is supported, while `-t > 1` returns an explicit error: BLAZE 2026-10-27 cannot compile its `std::thread::{scope,spawn}` implementation because `library/std/src/thread/lifecycle.rs` reaches an unsupported writable `static MIN`. This is a toolchain limitation, not a silent fallback or a compatibility claim. The target parallel contract remains ordered input chunks, ordered joins, one cross-file extension pass, and identical normalized serial/parallel results when a supported toolchain is available. No randomized hash ordering, global mutable extension state, or completion-order output is allowed. Stable hashes and sorted maps make duplicate and extension aggregation repeatable.

HTML rendering receives a clock so tests can fix its timestamp. The word-count browser visualization uses a fixed seed for reproducible layout; its identifier counts remain the compatibility data.

## Benchmarking

Use `benches/hyperfine.sh` for complete CLI wall-time and peak-RSS comparisons with CSV, JSON, and Markdown exports. Use `benches/library.sh` for repeated std-only library analysis on small, medium, and big local corpora. `BENCHMARKING.md` defines the metrics and records the debug-build baseline. `benches/profile.sh` optionally invokes Linux perf or Valgrind Callgrind; these external tools do not add crate dependencies.

## Migration and empirical compatibility

1. Establish the model, token stream, analysis pipeline, and C-like/Rust readers with focused golden fixtures.
2. Add discovery, CLI parsing, text warnings, thresholds, and exit-code tests.
3. Port readers by family, reusing shared machinery but checking each language against the Python oracle.
4. Port extensions in dependency order, then duplicate detection and cross-file aggregation.
5. Add XML, CSV, HTML, and Checkstyle renderers and output-file inference.
6. Add parallel execution when the selected toolchain supports it, then finish performance checks and the full language/option matrix.

Compatibility fixtures must be generated or compared against the original Python implementation; focused Rust assertions supplement them rather than replacing the oracle. A shared corpus covers every reader and important lexical edge cases; focused tests cover regressions rather than duplicating the entire Python suite. For each slice, run both tools with identical arguments and compare:

- normalized file/function metrics, names, signatures, locations, parameters, and extension fields;
- exact text/CSV/XML/Checkstyle output and stderr/exit status for fixed fixtures;
- duplicate blocks/rates, warning/whitelist/forgiveness behavior, excludes, gitignore, BOM/CRLF/invalid UTF-8, and malformed-input termination;
- serial versus parallel results and repeated-run determinism; HTML after timestamp normalization.

All validation uses `blaze check`, `blaze build`, `blaze test`, and `blaze run`; the Python reference is invoked only as the compatibility oracle.
