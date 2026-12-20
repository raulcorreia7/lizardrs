# Getting started

This tutorial takes you from installation to a CI-ready complexity gate. The
examples use upstream open-source projects so you can see `lizardrs` on real
code rather than a toy fixture.

## 1. Install

Choose one channel; full options are in [INSTALL.md](INSTALL.md).

```sh
# npm (Linux x64/arm64, macOS x64/arm64, Windows x64)
npm install -g lizardrs

# Cargo (Rust 1.88 or newer)
cargo install --locked --bin lizardrs --bin lizardrs-bench lizardrs

# Unix prebuilt installer
curl -fsSL https://raw.githubusercontent.com/raulcorreia7/lizardrs/main/scripts/install.sh | sh
```

Verify the binary:

```sh
lizardrs --version
# 1.26.2
```

`--version` prints the implemented `lizard` compatibility version. The
release/package version is maintained in `Cargo.toml` and `package.json`.

## 2. Analyze a real file

Clone Flask at the recorded revision and analyze its JSON helper module:

```sh
git clone https://github.com/pallets/flask.git
cd flask
git checkout 49943b5a94413a530761350f04e896f76e8d620e
lizardrs -t 8 src/flask/json/__init__.py
```

Recorded output:

```text
================================================
  NLOC    CCN   token  PARAM  length  location
------------------------------------------------
       5      2     52      2      32 dumps@13-44@src/flask/json/__init__.py
       6      2     65      3      28 dump@47-74@src/flask/json/__init__.py
       4      2     46      2      29 loads@77-105@src/flask/json/__init__.py
       4      2     51      2      28 load@108-135@src/flask/json/__init__.py
       2      1     33      2      33 jsonify@138-170@src/flask/json/__init__.py
1 file analyzed.
==============================================================
NLOC    Avg.NLOC  AvgCCN  Avg.token  function_cnt    file
--------------------------------------------------------------
     28       4.2     1.8       49.4         5     src/flask/json/__init__.py

===============================================================================================================
No thresholds exceeded (cyclomatic_complexity > 15 or length > 1000 or nloc > 1000000 or parameter_count > 100)
==========================================================================================
Total nloc   Avg.NLOC  AvgCCN  Avg.token   Fun Cnt  Warning cnt   Fun Rt   nloc Rt
------------------------------------------------------------------------------------------
        28       4.2     1.8       49.4        5            0      0.00    0.00
```

### What the columns mean

| Column | Meaning |
| --- | --- |
| `NLOC` | Non-blank, non-comment lines in the function. |
| `CCN` | Cyclomatic complexity: 1 plus decision points in the function. |
| `token` | Tokens consumed by the reader for the function. |
| `PARAM` | Number of parameters. |
| `length` | Inclusive line span from `start_line` to `end_line`. |
| `location` | `function@start_line-end_line@filename`. |

The footer reports totals and warnings. A function warns when a metric is
strictly greater than its active limit. `-t 8` uses eight workers; output is
deterministic across `-t 1` and `-t 8`.

## 3. Gate on a threshold

Run a stricter complexity limit with warnings-only output:

```sh
lizardrs -C 10 --warnings-only src/flask/app.py
echo $?
```

Recorded output and status:

```text
src/flask/app.py:641: warning: run has 50 NLOC, 13 CCN, 262 token, 6 PARAM, 124 length, 0 ND
src/flask/app.py:1145: warning: url_for has 55 NLOC, 13 CCN, 278 token, 7 PARAM, 121 length, 0 ND
src/flask/app.py:1267: warning: make_response has 65 NLOC, 16 CCN, 338 token, 2 PARAM, 141 length, 0 ND
1
```

Exit status `1` fails a CI step. To allow a small warning budget, use
`-i N` (for example `-i 2` tolerates two warnings). A negative value disables
threshold-failure exit status while still printing warnings.

> **Threshold scope:** text and warnings-only output use the CLI threshold
> flags (`-C`, `-N`, `--NS`, `--CogC`, `-L`, `-a`, `-T`). JSON and SARIF
> warnings use `--preset` or `--config` (plus `-T`). Keep the flags aligned
> with the output format your CI parses. See
> [CONFIGURATION.md](CONFIGURATION.md#threshold-scope-in-the-cli).

## 4. Add extension metrics

Enable cognitive complexity, nesting depth, nested structures, and Halstead
metrics for the same Flask module:

```sh
lizardrs -t 4 -E cognitive --CogC 15 -E nd -N 7 -E ns --NS 3 -E halstead \
  src/flask/json/__init__.py
```

Excerpt (all five functions were analyzed; summary is shown at the bottom):

```text
==============================================================================================
  NLOC    CCN   token  PARAM  length  CogC   ND    NS   H-volume  H-diff  H-effort  location
----------------------------------------------------------------------------------------------
       5      2     52      2      32     1     1     1    227.43    7.62   1731.97 dumps@13-44@src/flask/json/__init__.py
       6      2     65      3      28     2     1     1    304.31    9.63   2929.01 dump@47-74@src/flask/json/__init__.py
...
==========================================================================================
Total nloc   Avg.NLOC  AvgCCN  Avg.token  Avg.CogC  Avg.ND   Fun Cnt  Warning cnt   Fun Rt   nloc Rt
------------------------------------------------------------------------------------------
        28       4.2     1.8       49.4       1.0     0.8        5            0      0.00    0.00
```

The extension catalog and combinations are listed in
[CLI_REFERENCE.md](CLI_REFERENCE.md#extensions).

## 5. Machine-readable output

JSON output is suitable for dashboards, pull-request comments, and custom
gates. Pipe it to `jq` or parse it in your language of choice:

```sh
lizardrs -E cognitive --CogC 15 --json src/flask/json/__init__.py \
  | jq '.summary, .files[0].functions[0]'
```

Recorded output:

```json
{
  "files": 1,
  "functions": 5,
  "total_nloc": 28,
  "avg_ccn": 1.80,
  "warnings": 0
}
{
  "name": "dumps",
  "long_name": "dumps( obj : t . Any , ** kwargs : t . Any )",
  "start_line": 13,
  "end_line": 44,
  "nloc": 5,
  "length": 32,
  "ccn": 2,
  "token_count": 52,
  "parameter_count": 2,
  "extra": {
    "cognitive_complexity": 1
  }
}
```

Other machine-readable formats are available:

```sh
lizardrs --preset recommended --json src/ > complexity.json
lizardrs --preset recommended --sarif src/ > complexity.sarif
lizardrs --warnings-only -C 10 src/ > warnings.txt
lizardrs --cache .lizard-cache --csv src/ > metrics.csv
```

JSON contains `schema_version`, `tool`, `preset`, `summary`, `languages`, and
`files`. SARIF v2.1.0 contains rules and results under `runs[0]`. CSV is
row-oriented and headerless unless `-V` is passed.

## 6. Configure and automate

- Project-specific presets, excludes, thresholds, and custom languages:
  [CONFIGURATION.md](CONFIGURATION.md).
- Real-world commands and output excerpts on ripgrep, Flask, Cobra, Express,
  and Redis: [EXAMPLES.md](EXAMPLES.md).
- Complete flag reference and exit codes: [CLI_REFERENCE.md](CLI_REFERENCE.md).
- Embedding the library or C ABI: [LIBRARY.md](LIBRARY.md).
- Incremental analysis in git repositories:
  `lizardrs --diff origin/main --diff-lines --json .`

A minimal CI step:

```yaml
- name: Complexity gate
  run: lizardrs -t 4 -C 10 --warnings-only src/
```

A path that contains no recognized files prints `0 file analyzed.` and exits
with status `0`. Check the file extension against
[LANGUAGES.md](LANGUAGES.md), or disable ignore rules with `--no-gitignore`
when a path is inside an ignored directory.
