# Examples on well-known projects

These examples were run against pinned upstream checkouts of widely used
open-source projects. Outputs are recorded from Linux x86_64 release builds;
reproduce a checkout at the listed commit to get the same results.

| Project | Revision | Language | Command focus |
| --- | --- | --- | --- |
| [ripgrep](https://github.com/BurntSushi/ripgrep) | `3e85c6c148fdce38a99ceeb9d2780dc7b03b4a4f` | Rust | Multi-threaded repository scan |
| [Flask](https://github.com/pallets/flask) | `49943b5a94413a530761350f04e896f76e8d620e` | Python | Extensions and warnings |
| [Cobra](https://github.com/spf13/cobra) | `7e347144575b042e329f09a3d14110197f6d293a` | Go | Warning gate and duplicates |
| [Express](https://github.com/expressjs/express) | `43fca52d28a422c8be48fd489cbd4f2d6152bab6` | JavaScript | Single threshold violation |
| [Redis](https://github.com/redis/redis) | `41eb2cb372fb7b90b72004f4fe455a0195823f59` | C | Large-file warnings and summary |

The same projects are part of the 108-project benchmark corpus in
[benches/corpora.lock](../benches/corpora.lock); development checkouts can be
prepared with `just fetch-corpora`. For a standalone checkout:

```sh
git clone https://github.com/BurntSushi/ripgrep.git
git -C ripgrep checkout 3e85c6c148fdce38a99ceeb9d2780dc7b03b4a4f
```

## Rust: ripgrep

```sh
cd ripgrep
lizardrs -t 8 crates
```

Excerpt (first rows and summary; 2,975 functions, 28 warnings, exit status 1):

```text
================================================
  NLOC    CCN   token  PARAM  length  location
------------------------------------------------
       3      1     13      0       3 default@37-39@crates/cli/src/decompress.rs
       3      1     21      0       3 new@44-46@crates/cli/src/decompress.rs
      20      5    180      1      20 build@52-71@crates/cli/src/decompress.rs
       4      1     24      2       4 defaults@78-81@crates/cli/src/decompress.rs
...
==========================================================================================
Total nloc   Avg.NLOC  AvgCCN  Avg.token   Fun Cnt  Warning cnt   Fun Rt   nloc Rt
------------------------------------------------------------------------------------------
     37535      10.6     2.0       74.0     2975           28      0.01    0.06
```

Use `-w -C 10` to print only warning lines, or `--json` for the same summary
and per-function metrics.

## Python: Flask

Configured extensions on one module:

```sh
cd flask
lizardrs -E cognitive --CogC 15 -E nd -N 7 -E ns --NS 3 -E halstead \
  src/flask/json/__init__.py
```

The full table has one row per function; the first two rows show the added
metric columns:

```text
==============================================================================================
  NLOC    CCN   token  PARAM  length  CogC   ND    NS   H-volume  H-diff  H-effort  location
----------------------------------------------------------------------------------------------
       5      2     52      2      32     1     1     1    227.43    7.62   1731.97 dumps@13-44@src/flask/json/__init__.py
       6      2     65      3      28     2     1     1    304.31    9.63   2929.01 dump@47-74@src/flask/json/__init__.py
...
```

Warnings-only gate:

```sh
lizardrs -C 10 --warnings-only src/flask/app.py
# exit status 1
```

```text
src/flask/app.py:641: warning: run has 50 NLOC, 13 CCN, 262 token, 6 PARAM, 124 length, 0 ND
src/flask/app.py:1145: warning: url_for has 55 NLOC, 13 CCN, 278 token, 7 PARAM, 121 length, 0 ND
src/flask/app.py:1267: warning: make_response has 65 NLOC, 16 CCN, 338 token, 2 PARAM, 141 length, 0 ND
```

## Go: Cobra

```sh
cd cobra
lizardrs -t 4 -C 10 --warnings-only .
# 25 warning lines; exit status 1
```

First lines and final line:

```text
./command.go:674: warning: stripFlags has 29 NLOC, 14 CCN, 200 token, 2 PARAM, 37 length, 0 ND
./command.go:715: warning: argsMinusFirstX has 28 NLOC, 13 CCN, 219 token, 2 PARAM, 34 length, 0 ND
./command.go:821: warning: Traverse has 32 NLOC, 12 CCN, 238 token, 1 PARAM, 40 length, 0 ND
...
./flag_groups.go:225: warning: enforceFlagGroupsForCompletion has 44 NLOC, 16 CCN, 236 token, 0 PARAM, 66 length, 0 ND
```

Duplicate detection:

```sh
lizardrs -E duplicate . | tail -2
# Total duplicate rate: 22.06%
# Total unique rate: 86.56%
```

## JavaScript: Express

```sh
cd express
lizardrs -w -C 15 lib
# exit status 1
```

```text
lib/response.js:126: warning: send has 71 NLOC, 23 CCN, 418 token, 1 PARAM, 97 length, 0 ND
```

## C: Redis

```sh
cd redis
lizardrs -t 8 --warnings-only src/server.c
# 15 warning lines; exit status 1
```

First lines and final line:

```text
src/server.c:1608: warning: serverCron has 194 NLOC, 61 CCN, 1224 token, 3 PARAM, 302 length, 0 ND
src/server.c:1996: warning: beforeSleep has 97 NLOC, 27 CCN, 601 token, 1 PARAM, 217 length, 0 ND
...
src/server.c:8479: warning: main has 258 NLOC, 84 CCN, 1946 token, 2 PARAM, 364 length, 0 ND
```

Default report summary for the same file:

```sh
lizardrs -t 8 src/server.c
```

```text
==========================================================================================
Total nloc   Avg.NLOC  AvgCCN  Avg.token   Fun Cnt  Warning cnt   Fun Rt   nloc Rt
------------------------------------------------------------------------------------------
      6060      22.9     6.5      167.0      250           15      0.06    0.41
```

## Automation recipes

Generate machine-readable artifacts for a repository:

```sh
# Recommended per-language thresholds in JSON and SARIF
lizardrs --preset recommended --json src/ > complexity.json
lizardrs --preset recommended --sarif src/ > complexity.sarif

# Only changed functions since main
lizardrs --diff origin/main --diff-lines --json . > changed-complexity.json

# Reuse analysis cache for the same source tree
lizardrs --cache .lizard-cache --csv src/ > metrics.csv

# Allow two warnings, fail on the third
lizardrs -C 10 -i 2 --warnings-only src/
```

A GitHub Actions gate using the text thresholds:

```yaml
- name: Complexity gate
  run: lizardrs -t 4 -C 15 --warnings-only src/
```

Use `--json` or `--sarif` with `--preset recommended`/`--config` when the CI
consumer parses machine-readable reports; the two threshold paths are
documented in
[CONFIGURATION.md](CONFIGURATION.md#threshold-scope-in-the-cli).
