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
"$BLAZE" build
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
  target/debug/lizardrs "$@" > "$TMP/rust-$name"
  "$PYTHON" "$ROOT/../lizard/lizard.py" "$@" > "$TMP/python-$name"
  if ! cmp -s "$TMP/rust-$name" "$TMP/python-$name"; then
    diff -u "$TMP/python-$name" "$TMP/rust-$name" || true
    return 1
  fi
}

compare text "$TMP/sample.c"
compare csv --csv -V "$TMP/sample.c"
compare xml --xml "$TMP/sample.c"
compare checkstyle --checkstyle "$TMP/sample.c"

cat > "$TMP/extended.c" <<'EOF'
int add(int a, int b, int c, int d, int e) {
  bool flag = a;
  if (a && b) { return a; }
  return b;
}
int other(int a, int b, int c, int d, int e) {
  goto done;
  done: return 1;
}
EOF
cp "$TMP/extended.c" "$TMP/second.c"
for extension in exitcount gotocount boolcount statementcount duplicated_param_list nonstrict; do
  compare "csv-$extension" --csv -V "-E$extension" "$TMP/extended.c"
  compare "text-$extension" "-E$extension" "$TMP/extended.c"
done
compare dpl-two-files --csv -V -Eduplicated_param_list "$TMP/extended.c" "$TMP/second.c"
printf 'golden comparisons passed\n'
