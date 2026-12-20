#!/usr/bin/env bash
# Byte-for-byte report parity checks against original Python lizard.
set -euo pipefail
. "$(dirname -- "$0")/common.sh"

"$BLAZE" build --bin lizardrs
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT HUP INT TERM
BIN="$ROOT/target/debug/lizardrs"
REFERENCE="$ROOT/../lizard/lizard.py"

compare() {
  name="$1"
  shift
  if "$BIN" "$@" > "$TMP/rust-$name"; then rust_status=0; else rust_status=$?; fi
  if "$PYTHON" "$REFERENCE" "$@" > "$TMP/python-$name"; then python_status=0; else python_status=$?; fi
  if [ "$rust_status" -ne "$python_status" ]; then
    printf 'status mismatch for %s: rust=%s python=%s\n' "$name" "$rust_status" "$python_status" >&2
    return 1
  fi
  if cmp -s "$TMP/rust-$name" "$TMP/python-$name"; then
    return 0
  fi
  if [ "$name" = "html" ]; then
    # HTML embeds a wall-clock timestamp; normalize only that line.
    normalize() {
      sed '/<a href="http:\/\/www.lizard.ws\/">Lizard<\/a> on /s/ on .*/ on TIMESTAMP/' "$1"
    }
    if cmp -s <(normalize "$TMP/rust-$name") <(normalize "$TMP/python-$name"); then
      return 0
    fi
  fi
  diff -u "$TMP/python-$name" "$TMP/rust-$name" || true
  return 1
}

cat > "$TMP/sample.c" <<'EOF'
int add(int a, int b) {
  if (a > b && b) {
    return a;
  }
  return b;
}
int main() { return add(1, 2); }
EOF

compare text "$TMP/sample.c"
compare csv --csv -V "$TMP/sample.c"
compare xml --xml "$TMP/sample.c"
compare checkstyle --checkstyle "$TMP/sample.c"
compare html -H "$TMP/sample.c"
compare warnings -w -T nloc=1 "$TMP/sample.c"
compare warning-msvs --warning-msvs -T nloc=1 "$TMP/sample.c"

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
