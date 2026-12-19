#!/bin/sh
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"
BLAZE=${BLAZE:-$HOME/.cargo/bin/blaze}
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT HUP INT TERM

cat > "$TMP/sample.c" <<'EOF'
int add(int a, int b) {
  if (a > b && b) {
    return a;
  }
  return b;
}
int main() { return add(1, 2); }
EOF

compare() {
  name=$1
  shift
  "$BLAZE" run --bin lizardrs -- "$@" > "$TMP/rust-$name"
  python3 "$ROOT/../lizard/lizard.py" "$@" > "$TMP/python-$name"
  if ! cmp -s "$TMP/rust-$name" "$TMP/python-$name"; then
    diff -u "$TMP/python-$name" "$TMP/rust-$name" || true
    return 1
  fi
}

compare text "$TMP/sample.c"
compare csv --csv -V "$TMP/sample.c"
compare xml --xml "$TMP/sample.c"
compare checkstyle --checkstyle "$TMP/sample.c"
printf 'golden comparisons passed\n'
