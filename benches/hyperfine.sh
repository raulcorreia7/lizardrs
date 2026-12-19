#!/bin/sh
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"
BLAZE=${BLAZE:-$HOME/.cargo/bin/blaze}
HYPERFINE=${HYPERFINE:-hyperfine}
RUNS=${RUNS:-5}
WARMUP=${WARMUP:-1}
CORPUS=${CORPUS:-src}
OUT=${OUT:-benches/results}

mkdir -p "$OUT"
"$BLAZE" build
"$HYPERFINE" \
  --shell=bash \
  --warmup "$WARMUP" \
  --runs "$RUNS" \
  --metrics time_wall_clock:ms,memory_peak_resident:MiB \
  --export-csv "$OUT/cli.csv" \
  --export-json "$OUT/cli.json" \
  --export-markdown "$OUT/cli.md" \
  --command-name rust \
  --command-name python \
  "target/debug/lizardrs --csv '$CORPUS'" \
  "python3 '$ROOT/../lizard/lizard.py' --csv '$CORPUS'"
