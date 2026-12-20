# CLI reference

```text
lizardrs [OPTIONS] [PATH or FILE] ...
```

With no path, `lizardrs` scans `.`. Multiple paths and files are accepted.
Options may be written as `--name value`, `--name=value`, or attached to short
flags such as `-C10` and `-t8`. `--` ends option parsing.

`lizardrs --version` prints `1.26.2`, the implemented `lizard` compatibility
version. The release/package version is recorded in `Cargo.toml`,
`Cargo.lock`, and `npm/lizardrs/package.json`.

## Inputs and discovery

| Flag | Default | Behavior |
| --- | --- | --- |
| `-t, --working_threads N` | `1` | Worker threads. `N` must be positive. Output is deterministic across thread counts. |
| `-l, --languages NAME` | all | Restrict scanning to a language. Repeatable; see [LANGUAGES.md](LANGUAGES.md). |
| `-x, --exclude PATTERN` | none | Exclude matching paths. Repeatable. Config `exclude` patterns are appended. |
| `-s, --sort FIELD` | none | Sort function and warning rows by a metric column, highest first. |
| `--no-gitignore` | off | Do not respect `.gitignore` files. `lizardrs` respects them by default. |
| `-f, --input_file FILE` | none | Read newline-separated input paths from `FILE`, replacing positional paths. |
| `--diff [REF]` | none | Analyze only files modified in the working tree relative to `REF` (defaults to `HEAD`). |
| `--diff-lines` | off | Restrict functions to those intersecting changed hunks. Implies diff collection when `--diff` is not given. |
| `--cache DIR` | none | Use a persistent content-addressed analysis cache in `DIR`. |

## Thresholds and warnings

| Flag | Default | Behavior |
| --- | --- | --- |
| `-C, --CCN N` | `15` | Cyclomatic-complexity limit for text-style warnings. |
| `-L, --length N` | `1000` | Function line-span limit for text-style warnings. |
| `-a, --arguments N` | `100` | Parameter-count limit for text-style warnings. |
| `-N, --ND N` | `7` | Nesting-depth limit. Requires `-E nd`. |
| `--NS N` | `3` | Nested-structures limit. Requires `-E ns`. |
| `--CogC N` | `15` | Cognitive-complexity limit. Requires `-E cognitive`. |
| `-T, --Threshold FIELD=LIMIT` | none | Add or override a metric threshold. Repeatable. `FIELD` must be an output column such as `cyclomatic_complexity`, `nloc`, `length`, `parameter_count`, `token_count`, `max_nesting_depth`, `max_nested_structures`, or `cognitive_complexity`. |
| `-i, --ignore_warnings N` | `0` | Allow up to `N` warnings before exiting with status 1. A negative value disables threshold-failure exit status. |
| `-W, --whitelist FILE` | `whitelizard.txt` | Function whitelist for text warning suppression. If the default file is absent it is ignored. |

Threshold values are strict `>` comparisons; a metric equal to its limit does
not warn. A warning causes exit status `1` unless tolerated by `-i`.

### Threshold scope

The CLI preserves two threshold paths for compatibility with existing
outputs:

- **Text, `--warnings_only`, `--warning-msvs`, and HTML warnings** evaluate the
  CLI threshold map: the defaults above, the `-C`, `-L`, `-a`, `-N`, `--NS`,
  `--CogC` flags, and `-T` overrides. Use these flags for text CI gates.
- **JSON and SARIF reports** evaluate the engine `ProjectConfig` selected by
  `--preset` or `--config`, with `-T` overrides. Use `--preset recommended` or
  a TOML config for JSON/SARIF gates; the legacy `-C` family is not merged
  into the JSON/SARIF configuration threshold map. The C ABI exposes the
  engine `ProjectConfig` and takes no separate CLI threshold map.

CSV, XML, and Checkstyle outputs contain raw metrics rather than warning
gating. See [CONFIGURATION.md](CONFIGURATION.md) for the project threshold
schema and recommended presets.

## Warnings and suppression

- `--warnings_only` (also `--warnings-only`) and `-w` print only warning lines:
  `file:line: warning: function has ...`.
- `--warning-msvs` prints Visual Studio-style warning lines:
  `file(line): warning: function (signature) has ...`.
- `--warnings-to-stderr` moves warning output from the normal report to stderr.
- `--compact` omits trivial nested callback rows from text reports unless they
  trigger a warning.
- `-V, --verbose` changes structured output: CSV gains a header row and XML
  emits full function signatures instead of `(...)`.

Whitelist files contain one entry per line. A line is either `function_name`
or `file:function1,function2`; `#` starts a comment. The whitelist suppresses
matching functions in text warning evaluation.

Source comments can suppress specific metrics for the current function with
`#lizard forgives(metric1,metric2)`; place the comment on the function
signature line or inside the function body. Supported metric names include
`cyclomatic_complexity`, `length`, `parameter_count`, and extension metrics.
`#lizard forgive` and `#lizard forgive global` are also recognized by the
comment parser. Use comments only for intentional exceptions.

## Extensions

Enable extensions with `-E NAME` (repeatable). Names are case-insensitive.
`-m` / `--modified` is a shortcut for `-E modified`.

| Extension | Adds or changes | Notes |
| --- | --- | --- |
| `nd` | `max_nesting_depth` (`ND`) | Depth of control-flow nesting; set `-N`/`--ND`. |
| `ns` | `max_nested_structures` (`NS`) | Count of nested structures; set `--NS`. |
| `cognitive` | `cognitive_complexity` (`CogC`) | SonarSource-style cognitive complexity; set `--CogC`. |
| `halstead` | Halstead volume, difficulty, effort | Reports `H-volume`, `H-diff`, `H-effort`. |
| `io` | `fan_in`, `fan_out`, `general_fan_out` | Local/global call-degree metrics. |
| `duplicate` | Duplicate-block report | Token-based structural duplicate detection; appends duplicate and unique rates. |
| `duplicated_param_list` | Duplicate parameter-list detection | Finds functions with repeated parameter lists. |
| `complextags` | Complexity tags | Tags complex constructs for review. |
| `statementcount` | Statement count | Primarily C-family languages. |
| `exitcount` | Return/exit count | Counts function exits. |
| `gotocount` | `goto` count | Counts `goto` statements. |
| `boolcount` | Boolean-operator count | Counts logical operators in functions. |
| `dependencycount` | Dependency count | Counts dependencies/imports. |
| `wordcount` | Identifier frequency / HTML cloud | Writes `codecloud.html` in the current directory. |
| `dumpcomments` | Comment dump | Emits comments found by the reader. |
| `mccabe` | McCabe-style complexity adjustment | Fall-through switch cases do not add complexity. |
| `ignoreassert` | Assertion handling | Ignores complexity inside assertions. |
| `modified` | Modified CCN | Treats switch/case blocks as a single decision; alias `-m`. |
| `outside` | `*global*` pseudo-function | Includes code outside functions. |
| `cpre` | C preprocessor handling | Ignores code between `#else` and `#endif` in conditional blocks. |
| `nonstrict` | Non-strict parsing | More lenient token handling. |

`modified` order matters when combined with `nd`: pass `-E modified -E nd`
before `-N`. Extension metrics become available to `-s`, `-T`, `--csv`,
`--json`, and other renderers that expose extra columns.

## Output formats

| Flag(s) | Format | Notes |
| --- | --- | --- |
| default | Text report | Function table, per-file average table, warning section, and totals. |
| `-w, --warnings_only` | Warning lines | One line per warning; no summary table. |
| `--warning-msvs` | MSVS warning lines | File(line) format for Visual Studio/Jenkins parsers. |
| `--csv` | CSV | One row per function, no header by default. Core columns: `NLOC,CCN,token,PARAM,length,location,file,function,long_name,start,end`; extension columns are inserted before `location`. Add `-V` for a header row. |
| `--json` | JSON (`schema_version` `1.0`) | `tool`, `preset`, `summary`, `languages`, and `files` with `functions` and extension `extra` metrics. |
| `--sarif` | SARIF 2.1.0 | `runs[0].tool.driver` rules plus results for violations. |
| `--checkstyle` | Checkstyle XML | `checkstyle` version `4.3`; `source="lizard"` entries. |
| `-X, --xml` | cppncss-style XML | XML report suitable for Jenkins/cppncss consumers. |
| `-H, --html` | HTML | Report page with DataTables, jQuery, and threshold styling loaded from CDN assets. |
| `-o, --output_file FILE` | writes to file | Without an explicit format flag, the extension selects the format: `.html`, `.xml`, `.checkstyle.xml`, `.csv`, `.sarif`/`.sarif.json`, or `.json`. |

JSON function objects contain core fields such as `name`, `long_name`,
`start_line`, `end_line`, `nloc`, `length`, `ccn`, `token_count`,
`parameter_count`, and an `extra` object for extension metrics. See
[GETTING_STARTED.md](GETTING_STARTED.md#5-machine-readable-output) for a sample.

## Presets, configuration, and diff/cache

| Flag | Behavior |
| --- | --- |
| `--preset NAME` | Select `lizard` (default) or `recommended` per-language thresholds for JSON/SARIF warning evaluation. |
| `--config FILE` | Load a TOML config with presets, excludes, thresholds, and custom languages. See [CONFIGURATION.md](CONFIGURATION.md). |
| `--diff [REF]` | In a git worktree, scan modified files relative to `REF`. `--diff` with no reference uses `HEAD`. |
| `--diff-lines` | Filter reported functions to those overlapping changed diff hunks. |
| `--cache DIR` | Reuse unchanged file analyses across runs. Cache files are content-addressed and deterministic. |
| `-h, --help` | Print command help. |
| `--version` | Print the implemented `lizard` compatibility version (`1.26.2`). |

## Exit status

| Status | Meaning |
| --- | --- |
| `0` | Analysis completed with no unignored warnings. |
| `1` | One or more warnings exceeded the active threshold and `-i` tolerance. |
| `2` | Invalid arguments, configuration errors, I/O errors, or another command failure. |

Diagnostics from discovery or readers are written to stderr. Use
`--warnings-to-stderr` when stdout must hold only the report body.

## Examples

```sh
# Analyze the current tree with four workers
lizardrs -t 4 .

# Text gate: fail if any function exceeds cyclomatic complexity 10
lizardrs -t 8 -C 10 --warnings-only src/

# Add extension metrics and thresholds
lizardrs -t 4 -E cognitive --CogC 10 -E nd -N 4 -E ns --NS 3 src/

# Machine-readable gate with the recommended preset
lizardrs --preset recommended --json src/ > complexity.json
lizardrs --preset recommended --sarif src/ > complexity.sarif

# Report only changed functions against main
lizardrs --diff origin/main --diff-lines --json .

# Custom metric limit (applies to both text-style and JSON/SARIF maps)
lizardrs -T cyclomatic_complexity=8 --json src/
lizardrs -T cyclomatic_complexity=8 --warnings-only src/

# Duplicate detection and caching
lizardrs -E duplicate --csv src/ > metrics.csv
lizardrs --cache .lizard-cache -o report.html src/
```

For real-world examples and output excerpts, see
[EXAMPLES.md](EXAMPLES.md).
