#!/bin/sh
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"
BLAZE=${BLAZE:-$HOME/.cargo/bin/blaze}
ITERATIONS=${ITERATIONS:-5}
WARMUP=${WARMUP:-1}
OUT=${OUT:-benches/results}

mkdir -p "$OUT"
"$BLAZE" build

run_corpus() {
  label=$1
  shift
  "$BLAZE" run --bin lizardrs-bench -- \
    --label "$label" \
    --iterations "$ITERATIONS" \
    --warmup "$WARMUP" \
    --profile \
    "$@" > "$OUT/library-$label.csv"
}

run_corpus small --corpus "$ROOT/src"
run_corpus medium \
  --corpus "$ROOT/../lizard/lizard_core" \
  --corpus "$ROOT/../lizard/lizard_languages" \
  --corpus "$ROOT/../lizard/lizard_ext"
run_corpus big --corpus "$ROOT/../crispy-doom/src"
