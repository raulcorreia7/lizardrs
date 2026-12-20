# Contributing to lizardrs

Thanks for helping improve `lizardrs`. Bug reports, compatibility fixtures,
performance measurements, and focused changes are welcome.

## Set up

Required tools:

- Rust stable with `rustfmt` and `clippy` components.
- Python 3.11 or newer for the corpus manifest scripts and optional benchmark
  tooling. The library and CLI themselves have no Python runtime dependency.
- `git` for source management and for the corpus and diff tooling.
- Optional: `hyperfine`, Python `lizard 1.26.2`, and `just` for benchmarking
  and output parity checks.

```sh
rustup component add rustfmt clippy
cargo test --all-targets
cargo test --all-targets --features ffi
cargo run --release --bin original_suite
python3 benches/corpora.py check
python3 scripts/check_release.py
```

Run the complete local gate with `just check`, or run the equivalent commands
directly:

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo clippy --all-targets --features ffi -- -D warnings
cargo test --all-targets
cargo test --all-targets --features ffi
python3 benches/corpora.py check
python3 scripts/check_release.py
python3 scripts/check_docs.py
cargo run --release --bin original_suite
```

Golden report checks and benchmark comparisons require the sibling Python
lizard checkout (`../lizard`) or an installed Python `lizard 1.26.2`
distribution:

```sh
just golden
just bench-realworld --langs go --repos cobra --threads 1 --runs 1
```

Fetching the optional benchmark corpora is network-heavy but pinned to exact
revisions:

```sh
just fetch-corpora
just verify-corpora
```

## Project rules

- Keep the crate dependency-free. `Cargo.toml` `[dependencies]` is empty by
  design; standard-library and POSIX-only implementations are preferred.
- Preserve the five-layer dependency boundaries in `ARCHITECTURE.md`.
  `tests/layer_boundaries.rs` enforces that imports only point downward through
  `core -> lex -> domain -> runtime -> surface`.
- Preserve compatibility with `lizard 1.26.2`. Add or update a focused test
  when changing parsing, metrics, extension behavior, output formatting, or
  CLI behavior. If a change touches compatibility, run
  `cargo run --release --bin original_suite` and, when available,
  `just golden`.
- Keep extensions stateless and thread-safe. Do not add global mutable state,
  worker-side printing, or direct filesystem side effects in library code.
- Avoid unrelated edits and generated artifacts. Do not commit `target/`,
  `benches/corpora/`, `dist/`, or Python bytecode.
- Document user-visible behavior in `README.md` or the relevant file under
  `docs/`; keep benchmark methodology in `BENCHMARKING.md` and release steps in
  `docs/RELEASING.md`.
- Follow conventional commit subjects when practical, for example
  `fix(cli): reject empty exclude pattern` or
  `docs(install): clarify npm package scope`.
- Keep documentation in sentence case, without em dashes or en dashes. Link
  generated benchmark reports instead of copying full tables. Run
  `python3 scripts/check_docs.py` before opening a pull request; it checks
  relative links, anchors, code fences, whitespace, and generated report
  provenance.

## Design and architecture

Read `ARCHITECTURE.md` and `DESIGN.md` before changing module ownership. Public
API additions should be placed in `src/lib.rs` deliberately and must keep the
layered dependency graph valid. Private implementation details belong inside
the lowest layer that owns the behavior.

## Pull requests

Include:

- The user-visible problem and the change made.
- The commands or tests run and their results.
- Any compatibility or benchmark evidence when behavior or performance changes.
- Migration notes if a public API or CLI behavior changes.

Keep pull requests focused. Maintainers may ask for a smaller change when a
patch mixes unrelated architecture, formatting, and behavior changes.

## Reporting issues

Use the GitHub issue templates for reproducible bugs and feature requests.
Include the `lizardrs --version` output, operating system and architecture,
the exact command, expected output, and actual output. Do not post secrets,
tokens, or private source content. Security reports belong in the private
process described in `SECURITY.md`.
