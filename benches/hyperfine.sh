#!/bin/sh
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"
BLAZE=${BLAZE:-$(command -v blaze || printf '%s' "$HOME/.cargo/bin/blaze")}
if [ -z "${PYTHON:-}" ]; then
  if [ -x "$ROOT/.venv/bin/python" ]; then
    PYTHON="$ROOT/.venv/bin/python"
  elif [ -x "$ROOT/../lizardrs/.venv/bin/python" ]; then
    PYTHON="$ROOT/../lizardrs/.venv/bin/python"
  else
    PYTHON=python3
  fi
fi
HYPERFINE=${HYPERFINE:-hyperfine}
RUNS=${RUNS:-5}
WARMUP=${WARMUP:-1}
CORPUS=${CORPUS:-src}
OUT=${OUT:-benches/results}
TOOLCHAIN=${TOOLCHAIN:-blaze}
PROFILE=${PROFILE:-debug}
EXTRA_ARGS=${EXTRA_ARGS:-}

mkdir -p "$OUT"
case "$TOOLCHAIN:$PROFILE" in
  blaze:debug)
    "$BLAZE" build --bin lizardrs
    RUST_BIN="$ROOT/target/debug/lizardrs"
    ;;
  blaze:release)
    "$BLAZE" build --release --bin lizardrs
    RUST_BIN="$ROOT/target/release/lizardrs"
    ;;
  cargo:release)
    CARGO_TARGET_DIR="$ROOT/target/cargo-release" cargo build --release --bin lizardrs
    RUST_BIN="$ROOT/target/cargo-release/release/lizardrs"
    ;;
  *)
    printf 'Unsupported TOOLCHAIN:PROFILE = %s:%s\n' "$TOOLCHAIN" "$PROFILE" >&2
    exit 2
    ;;
esac

RUST_ARGS=${RUST_ARGS:-$EXTRA_ARGS}
PY_ARGS=${PY_ARGS:-$EXTRA_ARGS}

"$HYPERFINE" \
  --shell=bash \
  --warmup "$WARMUP" \
  --runs "$RUNS" \
  --metrics time_wall_clock:ms,memory_peak_resident:MiB \
  --export-csv "$OUT/cli.csv" \
  --export-json "$OUT/cli.json" \
  --export-markdown "$OUT/cli.md" \
  --command-name "rust-$TOOLCHAIN-$PROFILE" \
  --command-name python \
  "'$RUST_BIN' $RUST_ARGS --csv '$CORPUS'" \
  "PYTHONPATH='$ROOT/../lizard' '$PYTHON' -m lizard $PY_ARGS --csv '$CORPUS'"
