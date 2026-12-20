# Developer task runner for lizardrs.
# Override any variable from the environment or CLI, e.g.:
#   just CORPUS=benches/corpora THREADS="1 4 8" bench-cli

cargo   := env_var_or_default("CARGO", "cargo")
blaze   := env_var_or_default("BLAZE", "blaze")
corpus  := env_var_or_default("CORPUS", "src")
threads := env_var_or_default("THREADS", "1 2 4 8 16")
runs    := env_var_or_default("RUNS", "5")
out     := env_var_or_default("OUT", "benches/results")

# Default recipe: list available tasks.
default:
    @just --list

# Run formatting, Clippy, tests, layer boundaries, corpus integrity, docs, and parity.
check: check-release check-docs fmt-check clippy test test-ffi test-layers check-corpora parity

# Format all Rust sources in place.
fmt:
    {{cargo}} fmt

# Verify Rust source formatting without modifying files.
fmt-check:
    {{cargo}} fmt --check

# Run Clippy with warnings denied for default and FFI feature sets.
clippy:
    {{cargo}} clippy --all-targets -- -D warnings
    {{cargo}} clippy --all-targets --features ffi -- -D warnings

# Run all Cargo test targets.
test:
    {{cargo}} test --all-targets

# Run all Cargo test targets with the C ABI feature enabled.
test-ffi:
    {{cargo}} test --all-targets --features ffi

# Verify architectural layer boundaries.
test-layers:
    {{cargo}} test --test layer_boundaries

# Validate Cargo, CHANGELOG, and npm release metadata consistency.
check-release:
    python3 scripts/check_release.py

# Validate documentation links, formatting, and generated benchmark reports.
check-docs:
    python3 scripts/check_docs.py

# Run the 6,661-vector upstream parity suite in release mode.
parity:
    {{cargo}} run --release --bin original_suite

# Run golden output comparisons against Python lizard.
golden:
    BLAZE={{blaze}} sh benches/golden.sh

# Build and run all tests and parity checks via Blaze.
blaze-all:
    {{blaze}} build
    {{blaze}} test
    {{blaze}} run --release --bin original_suite

# Build optimized release binaries and the FFI static archive.
release:
    {{cargo}} build --release --features ffi --bin lizardrs --bin lizardrs-bench
    {{cargo}} rustc --release --features ffi --lib --crate-type staticlib

# Compare lizardrs vs original Python lizard on one corpus with hyperfine.
bench: bench-cli

bench-cli:
    CORPUS="{{corpus}}" THREADS="{{threads}}" RUNS="{{runs}}" OUT="{{out}}" ./benches/bench.sh

# Library-only microbenchmark (no process startup; optional profiling driver).
bench-library *args:
    {{cargo}} run --release --bin lizardrs-bench -- {{corpus}} {{args}}

# Fetch pinned upstream benchmark corpora (all or specific languages).
fetch-corpora *langs:
    python3 benches/corpora.py fetch {{langs}}

# Validate corpus coverage (>=3 projects/language) and pinned revisions.
check-corpora:
    python3 benches/corpora.py check

# Validate all fetched corpus checkouts against the pinned lockfile.
verify-corpora:
    python3 benches/corpora.py check --fetched

# Run real-world CLI benchmarks against Python lizard across all selected corpora.
bench-realworld *args:
    THREADS="{{threads}}" RUNS="{{runs}}" OUT="{{out}}/realworld" python3 benches/realworld.py {{args}}

# Remove build artifacts and temporary benchmark outputs.
clean:
    {{cargo}} clean
