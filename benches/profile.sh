#!/bin/sh
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"
BLAZE=${BLAZE:-$HOME/.cargo/bin/blaze}
CORPUS=${CORPUS:-$ROOT/src}
OUT=${OUT:-benches/results}
MODE=${MODE:-perf}

mkdir -p "$OUT"
"$BLAZE" build

case "$MODE" in
  perf)
    perf record -o "$OUT/perf.data" -- \
      "$ROOT/target/debug/lizardrs" --csv "$CORPUS" > /dev/null
    perf report -i "$OUT/perf.data" --stdio > "$OUT/perf-report.txt"
    ;;
  stat)
    perf stat -e cycles,instructions -o "$OUT/perf-stat.txt" -- \
      "$ROOT/target/debug/lizardrs" --csv "$CORPUS" > /dev/null
    ;;
  callgrind)
    valgrind --tool=callgrind \
      --callgrind-out-file="$OUT/callgrind.out" \
      "$ROOT/target/debug/lizardrs" --csv "$CORPUS" > /dev/null
    callgrind_annotate "$OUT/callgrind.out" > "$OUT/callgrind.txt"
    ;;
  *)
    printf 'MODE must be perf, stat, or callgrind\n' >&2
    exit 2
    ;;
esac
