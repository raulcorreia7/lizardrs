#!/usr/bin/env bash
# Compare lizardrs and Python lizard CLI output on a fixed corpus.
set -euo pipefail
. "$(dirname -- "$0")/common.sh"

MODE="${MODE:-perf}"
BIN="$ROOT/target/debug/lizardrs"
mkdir -p "$OUT"
"$BLAZE" build --bin lizardrs

case "$MODE" in
  perf)
    perf record -o "$OUT/perf.data" -- "$BIN" --csv "$CORPUS" > /dev/null
    perf report -i "$OUT/perf.data" --stdio > "$OUT/perf-report.txt"
    ;;
  stat)
    perf stat -e cycles,instructions -o "$OUT/perf-stat.txt" -- "$BIN" --csv "$CORPUS" > /dev/null
    ;;
  callgrind)
    valgrind --tool=callgrind --callgrind-out-file="$OUT/callgrind.out" \
      "$BIN" --csv "$CORPUS" > /dev/null
    callgrind_annotate "$OUT/callgrind.out" > "$OUT/callgrind.txt"
    ;;
  *)
    printf 'MODE must be perf, stat, or callgrind\n' >&2
    exit 2
    ;;
esac
