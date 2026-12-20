# Configuration

`lizardrs` reads an optional TOML file passed with `--config FILE`. It supports
presets, path exclusions, per-language thresholds, and declarative custom
languages without any third-party TOML dependency.

## Format

The built-in parser accepts a focused TOML subset:

- comments start with `#`;
- strings use single or double quotes;
- booleans are `true` or `false`;
- arrays are single-line, for example `exclude = ["*/vendor/*", "*.min.js"]`;
- tables are `[defaults]` and `[languages.NAME]`;
- custom languages use repeated `[[custom_languages]]` array tables;
- unknown tables or keys are errors with a line number.

Multi-line arrays and multi-line strings are not supported; keep every value on
one line.

## Top-level keys

| Key | Values | Effect |
| --- | --- | --- |
| `preset` | `"lizard"` or `"recommended"` | Selects the base threshold table. |
| `exclude` | array of glob patterns | Additional exclusions; patterns use the same matcher as `-x` and are appended to it. |
| `[defaults]` | threshold keys | Base overrides for languages without a more specific entry. |
| `[languages.NAME]` | threshold keys | Per-language overrides. Keys are lower-case language names such as `python`, `rust`, `javascript`, `go`, or `c`. |

Path patterns match discovered paths, which often begin with `./`. Use a
leading wildcard or both path segments, for example
`exclude = ["*/vendor/*"]`, rather than `"vendor/*"`. This was verified with a
`src/` and `*/vendor/*` test tree: `"*/vendor/*"` excluded vendor files while
`"vendor/*"` did not.

## Threshold keys

Integers are accepted for the following keys in `[defaults]` and
`[languages.NAME]`:

| Key | Aliases | Metric |
| --- | --- | --- |
| `ccn` | `cyclomatic_complexity` | Cyclomatic complexity |
| `nloc` | | Non-comment lines |
| `params` | `arguments`, `parameter_count` | Parameter count |
| `length` | | Function line span |
| `tokens` | `token_count` | Token count |
| `nd` | `max_nesting_depth` | Maximum nesting depth |
| `ns` | `max_nested_structures` | Maximum nested structures |
| `cognitive` | `cognitive_complexity`, `cogc` | Cognitive complexity |

A metric warns when it is strictly greater than its configured limit. A
`[languages.NAME]` entry overrides `[defaults]`, which overrides the selected
preset. Explicit CLI overrides (for example
`-T cyclomatic_complexity=8`) take precedence where that threshold map is
used.

## Presets

`preset = "lizard"` (the default) mirrors the original lizard thresholds for
`ProjectConfig`: CCN 15, NLOC 1000, PARAM 100, ND 7, NS 3, CogC 15. Optional
`length` and `tokens` caps are unset unless configured.

`preset = "recommended"` selects thresholds grounded in published style and
linter guidance. CLI text defaults still have their own compatibility flags;
see [Threshold scope in the CLI](#threshold-scope-in-the-cli).

| Language group | CCN | NLOC | Params | Length | ND | NS | CogC |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| C, C++, Objective-C | 15 | 80 | 6 | 120 | 4 | 3 | 15 |
| Rust | 12 | 60 | 7 | 100 | 4 | 3 | 15 |
| Python, GDScript | 10 | 50 | 5 | 80 | 4 | 3 | 15 |
| JavaScript, TypeScript, TSX/JSX, Vue, Svelte | 10 | 50 | 4 | 80 | 4 | 3 | 15 |
| Java, C#, Kotlin, Swift, Scala, Dart, Groovy | 10 | 50 | 5 | 80 | 4 | 3 | 15 |
| Go | 10 | 60 | 5 | 100 | 4 | 3 | 15 |
| PHP, Ruby, Perl, Lua, Zig, Solidity, R | 10 | 50 | 5 | 80 | 4 | 3 | 15 |
| OCaml, F#, Erlang | 12 | 50 | 5 | 80 | 4 | 3 | 15 |
| Fortran, PL/SQL, COBOL, Structured Text, TTCN-3 | 15 | 100 | 7 | 150 | 5 | 3 | 15 |
| Twig, Gherkin | 8 | 40 | 4 | 60 | 3 | 3 | 10 |
| Fallback for other languages | 10 | 60 | 5 | 100 | 4 | 3 | 15 |

The recommended values draw from NIST/McCabe, MISRA C/clang-tidy, Rust
Clippy, Ruff/Pylint, ESLint/SonarJS, SonarSource cognitive-complexity
guidance, Checkstyle/Roslyn/Detekt/SwiftLint, and `gocyclo`/`gocognit`.

## Threshold scope in the CLI

The CLI currently exposes two threshold maps:

- **Text, `--warnings_only`, `--warning-msvs`, and HTML warnings** use the
  legacy CLI map: defaults from `-C`, `-L`, `-a`, `-N`, `--NS`, `--CogC`, plus
  `-T` overrides. TOML `[defaults]`/`[languages.*]` values and `--preset`
  affect JSON/SARIF threshold evaluation, not text-style warning tables.
- **JSON, SARIF, and library/C ABI reports** evaluate `ProjectConfig`, selected
  by `--preset`/`--config`, with `-T` overrides available through the CLI and
  library API.

Keep CI gates consistent with the format they read: use `--json` or `--sarif`
with `--preset`/`--config`, or use `-C`/`-T` with text and warning-only output.
Library callers should inspect `ProjectConfig::violated_thresholds` directly.

## Full example

```toml
preset = "recommended"
exclude = ["*/vendor/*", "*.min.js"]

[defaults]
ccn = 10

[languages.python]
ccn = 8
params = 4

[[custom_languages]]
name = "Acme"
extensions = ["acme"]
conditions = ["if", "for", "while", "&&", "||"]
function_keyword = "fn"
block_style = "brace"
c_comments = false
hash_comments = false
```

With this config, `lizardrs --config lizard.toml --json src` analyzes matching
files, skips vendor/minified paths, and uses the configured thresholds in the
JSON report. To gate text warnings on Python with CCN 8, pass `-C 8` (or use
`--json`).

## Custom languages

Each `[[custom_languages]]` entry declares a reader without writing Rust:

| Key | Default | Meaning |
| --- | --- | --- |
| `name` | empty | Display name; currently informational. |
| `extensions` | `[]` | File extensions without dots, for example `["acme"]`. |
| `conditions` | `["if", "for", "while", "&&", "||"]` | Tokens that add one to cyclomatic complexity. |
| `function_keyword` | `"fn"` | Token introducing a function/declaration. |
| `block_style` | `"brace"` | `"brace"` for `{}` blocks or `"indent"` for indentation-delimited blocks. |
| `c_comments` | `true` | Recognize C-style `//` and `/* ... */` comments. |
| `hash_comments` | `false` | Recognize `#` comments. |
| `case_insensitive` | `false` | Treat conditions/keywords case-insensitively. |

Create `sample.acme`:

```acme
fn alpha(x) {
  if (x > 0 && x < 10) {
    return x;
  }
  return 0;
}
```

Run:

```sh
lizardrs --config lizard.toml sample.acme
```

The function is reported with `NLOC 6`, `CCN 3`, `token 25`, `PARAM 1`, and
`length 6`, confirming that `fn` and the `if`/`&&` conditions were recognized.

## Exclusions and whitelists

- `exclude` in TOML and `-x` on the CLI filter discovered paths before analysis.
  Gitignore filtering is on by default; disable it with `--no-gitignore`.
- `-W FILE` loads a text whitelist of function names (`hot`) or file-scoped
  entries (`src/app.py:hot,warm`). Lines may contain `#` comments. The default
  filename `whitelizard.txt` is loaded from the current directory if present.
- Inline forgiveness comments apply to the current function, so place them on
  the function signature line or inside the function body, for example
  `# lizard forgives(cyclomatic_complexity)`. Supported metric names include
  `cyclomatic_complexity`, `length`, `parameter_count`, and extension metrics.
