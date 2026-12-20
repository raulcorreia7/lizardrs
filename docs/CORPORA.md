# Real-world benchmark corpora

The benchmark corpus manifest is `benches/corpora.toml`, with every upstream
checkout pinned to an exact commit SHA in `benches/corpora.lock`. The corpus
contains **108 distinct upstream open-source projects across 36 language
categories**, with **at least three projects for every language category**.
Projects are selected as established, widely used upstream codebases rather
than hand-written fixtures; the table below lists the selected projects per
category.

| Language | Projects | Upstream repositories |
| --- | ---: | --- |
| `c` | 3 | `redis`, `sqlite`, `nginx` |
| `cobol` | 3 | `gnucobol`, `carddemo`, `cobol-programming-course` |
| `cpp` | 3 | `fmt`, `nlohmann-json`, `googletest` |
| `csharp` | 3 | `Humanizer`, `Newtonsoft.Json`, `AutoMapper` |
| `dart` | 3 | `http`, `shelf`, `bloc` |
| `erlang` | 3 | `otp`, `cowboy`, `rebar3` |
| `fortran` | 3 | `lapack`, `wrf`, `stdlib` |
| `fsharp` | 3 | `fsharp`, `FSharp.Data`, `Fantomas` |
| `gdscript` | 3 | `pixelorama`, `dialogic`, `lorien` |
| `gherkin` | 3 | `gherkin`, `cucumber-js`, `behave` |
| `go` | 3 | `cobra`, `gin`, `viper` |
| `groovy` | 3 | `spock`, `groovy`, `grails-core` |
| `java` | 3 | `gson`, `commons-lang`, `guava` |
| `javascript` | 3 | `express`, `axios`, `webpack` |
| `kotlin` | 3 | `kotlinx.coroutines`, `okhttp`, `kotlinx.serialization` |
| `lua` | 3 | `lapis`, `kong`, `lua-language-server` |
| `objc` | 3 | `AFNetworking`, `SDWebImage`, `CocoaLumberjack` |
| `ocaml` | 3 | `ocaml`, `dune`, `ocamlformat` |
| `perl` | 3 | `mojo`, `munin`, `ack3` |
| `php` | 3 | `monolog`, `laravel-framework`, `guzzle` |
| `plsql` | 3 | `utPLSQL`, `pljson`, `db-sample-schemas` |
| `python` | 3 | `django`, `flask`, `requests` |
| `r` | 3 | `ggplot2`, `dplyr`, `shiny` |
| `ruby` | 3 | `rack`, `rails`, `sidekiq` |
| `rust` | 3 | `ripgrep`, `serde`, `tokio` |
| `scala` | 3 | `cats`, `http4s`, `zio` |
| `solidity` | 3 | `openzeppelin-contracts`, `uniswap-v4-core`, `solmate` |
| `st` | 3 | `openplc-v3`, `beremiz`, `trust-platform` |
| `svelte` | 3 | `svelte`, `immich`, `open-webui` |
| `swift` | 3 | `swift-algorithms`, `Alamofire`, `vapor` |
| `tsx` | 3 | `radix-primitives`, `material-ui`, `chakra-ui` |
| `ttcn` | 3 | `osmo-ttcn3-hacks`, `ntt`, `net-test-suites` |
| `twig` | 3 | `twig`, `symfony-demo`, `bolt` |
| `typescript` | 3 | `zod`, `nest`, `typeorm` |
| `vue` | 3 | `vue-core`, `nuxt`, `element-plus` |
| `zig` | 3 | `zls`, `zig`, `zap` |

`c` and `cpp` share the reference C/C++ reader but are tracked separately here
so both C and C++ source collections have at least three projects.

## Fetch and verify

```sh
# Validate manifest coverage (>=3 projects per language) and pin format.
just check-corpora

# Fetch all 108 projects at their pinned commits into benches/corpora/.
just fetch-corpora

# Or fetch selected language categories.
python3 benches/corpora.py fetch c rust python svelte

# After fetching, verify checked-out HEADs and configured subdirectories.
just verify-corpora
```

The fetch script performs shallow, revision-pinned checkouts (`git fetch
--depth 1 origin <sha>`), skips checkouts already at the pinned SHA, and
verifies that each configured `subdir` exists. `benches/corpora/` is ignored by
git so the benchmark data does not bloat the repository.

## Benchmark suite

`benches/realworld.py` runs `hyperfine` (wall time, CPU/user/system time, and
peak RSS) for `lizardrs` and the original Python reference on every selected
corpus, across configured thread counts. It reads figures from the hyperfine
JSON summary and writes raw JSON plus `summary.md`, `summary.csv`,
`summary.json`, `projects.md`, `projects.csv`, and SVG charts. Case rows show
hyperfine means and standard deviations; failed commands are excluded from
timing figures and speedup:

```sh
# Full corpus matrix, threads 1/2/4/8/16.
just bench-realworld --threads 1,2,4,8,16 --runs 5 --warmup 1

# Selected languages/repositories (useful for quick regression runs).
python3 benches/realworld.py --langs "c rust python" --repos "redis ripgrep django" \
  --threads 1,16 --runs 3 --out /tmp/lizardrs-bench

# Opt in to the canonical CSV parity gate for selected corpora.
python3 benches/realworld.py --langs go --repos cobra --parity --no-build

# Internal library-only benchmark (no per-process startup; not a comparison run).
just bench-library --iterations 5 --warmup 1
```

The benchmark suite includes representative compiler/runtime, systems, web,
data, UI, and domain-specific repositories; it intentionally uses upstream
source trees rather than synthetic micro-fixtures. For thread-scaling runs,
prefer `THREADS=1,2,4,8,16` on a representative subset or the full suite when
the host is otherwise idle so wall-clock numbers remain meaningful.
