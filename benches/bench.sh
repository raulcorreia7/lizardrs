#!/usr/bin/env bash
# Compare lizardrs against the original Python lizard on one corpus.
# Env: CORPUS THREADS RUNS WARMUP OUT PYTHON RUST_ARGS PY_ARGS COMMAND_TIMEOUT BUILD
set -euo pipefail
. "$(dirname -- "$0")/common.sh"

BUILD="${BUILD:-1}"
RUNS="${RUNS:-5}"
WARMUP="${WARMUP:-1}"
THREADS="${THREADS:-1,2,4,8,16}"
OUT="${OUT:-$ROOT/benches/results}"
LIZARDRS_BIN="${LIZARDRS_BIN:-$ROOT/target/release/lizardrs}"
COMMAND_TIMEOUT="${COMMAND_TIMEOUT:-60}"
RUST_ARGS="${RUST_ARGS:-}"
PY_ARGS="${PY_ARGS:-}"

if [ "$BUILD" = "1" ]; then
  "$CARGO" build --release --bin lizardrs
fi
[ -x "$LIZARDRS_BIN" ] || {
  printf 'error: lizardrs binary not found: %s\n' "$LIZARDRS_BIN" >&2
  exit 1
}
mkdir -p "$OUT"

timeout_prefix=""
if command -v timeout >/dev/null 2>&1; then
  timeout_prefix="$(command -v timeout) --signal=TERM --kill-after=5 ${COMMAND_TIMEOUT}s "
fi

thread_values=()
IFS=', ' read -r -a thread_values <<< "${THREADS//,/ }"
command_args=()
for t in "${thread_values[@]}"; do
  [ -n "$t" ] || continue
  if [ "${#thread_values[@]}" -eq 1 ]; then
    rust_name="lizardrs"
    python_name="python-lizard"
  else
    rust_name="lizardrs-t${t}"
    python_name="python-lizard-t${t}"
  fi
  rust_cmd="${timeout_prefix}'$LIZARDRS_BIN' -t $t --csv '$CORPUS' $RUST_ARGS"
  python_cmd="${timeout_prefix}'$PYTHON' -m lizard -t $t --csv '$CORPUS' $PY_ARGS"
  command_args+=(
    --command-name "$rust_name" "$rust_cmd"
    --command-name "$python_name" "$python_cmd"
  )
done

printf 'Benchmarking lizardrs vs original python lizard\n'
printf '  corpus: %s\n  threads: %s\n  runs: %s (warmup %s)\n\n' "$CORPUS" "$THREADS" "$RUNS" "$WARMUP"

"$HYPERFINE" \
  --shell=bash \
  --ignore-failure=124,137 \
  --warmup "$WARMUP" \
  --runs "$RUNS" \
  --metrics time_wall_clock:ms,time_cpu:ms,time_user:ms,time_system:ms,memory_peak_resident:MiB \
  --export-json "$OUT/cli.json" \
  --export-csv "$OUT/cli.csv" \
  --export-markdown "$OUT/cli.md" \
  "${command_args[@]}"

printf '\nResults written to:\n  %s/cli.md\n  %s/cli.csv\n  %s/cli.json\n' "$OUT" "$OUT" "$OUT"
