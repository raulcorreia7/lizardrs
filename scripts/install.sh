#!/bin/sh
# Install prebuilt lizardrs binaries from GitHub Releases.
set -eu

REPO="raulcorreia7/lizardrs"
VERSION="${LIZARDRS_VERSION:-}"
INSTALL_DIR="${LIZARDRS_INSTALL_DIR:-$HOME/.local/bin}"
WITH_LIBRARY="${LIZARDRS_WITH_LIBRARY:-0}"
LIB_DIR="${LIZARDRS_LIB_DIR:-$HOME/.local/lib}"
INCLUDE_DIR="${LIZARDRS_INCLUDE_DIR:-$HOME/.local/include}"

usage() {
  cat <<'EOF'
Install prebuilt lizardrs binaries from GitHub Releases.

Usage: install.sh [options]

Options:
  --version TAG         Release tag to install (default: latest, e.g. v0.1.0)
  --install-dir DIR     Binary directory (default: $HOME/.local/bin)
  --with-library        Also install liblizardrs.a and lizardrs.h
  -h, --help            Show this help

Environment:
  LIZARDRS_VERSION        Same as --version
  LIZARDRS_INSTALL_DIR    Same as --install-dir
  LIZARDRS_WITH_LIBRARY   Set to 1 to install the static library and C header
  LIZARDRS_LIB_DIR        Library directory (default: $HOME/.local/lib)
  LIZARDRS_INCLUDE_DIR    Header directory (default: $HOME/.local/include)
  LIZARDRS_DOWNLOAD_BASE  Override the release download URL base
EOF
}

fail() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}

download() {
  if command -v curl >/dev/null 2>&1; then
    case "$1" in
      https://*) curl --proto '=https' --tlsv1.2 -fsSL "$1" -o "$2" ;;
      *) curl -fsSL "$1" -o "$2" ;;
    esac
  elif command -v wget >/dev/null 2>&1; then
    wget -qO "$2" "$1"
  else
    fail "curl or wget is required"
  fi
}

while [ "$#" -gt 0 ]; do
  case "$1" in
    --version)
      [ "$#" -ge 2 ] || fail "--version requires a value"
      VERSION="$2"
      shift 2
      ;;
    --version=*)
      VERSION="${1#*=}"
      shift
      ;;
    --install-dir)
      [ "$#" -ge 2 ] || fail "--install-dir requires a value"
      INSTALL_DIR="$2"
      shift 2
      ;;
    --install-dir=*)
      INSTALL_DIR="${1#*=}"
      shift
      ;;
    --with-library)
      WITH_LIBRARY=1
      shift
      ;;
    -h | --help)
      usage
      exit 0
      ;;
    *)
      fail "unknown argument: $1"
      ;;
  esac
done

TMP_ROOT="$(mktemp -d "${TMPDIR:-/tmp}/lizardrs.XXXXXX")" || fail "could not create a temporary directory"
cleanup() {
  rm -rf "$TMP_ROOT"
}
trap cleanup EXIT HUP INT TERM

if [ -z "$VERSION" ]; then
  download "https://api.github.com/repos/${REPO}/releases/latest" "$TMP_ROOT/latest.json"
  VERSION="$(sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' "$TMP_ROOT/latest.json" | sed -n '1p')"
  [ -n "$VERSION" ] || fail "could not determine the latest release tag; set LIZARDRS_VERSION"
fi
case "$VERSION" in
  v*) ;;
  *) VERSION="v${VERSION}" ;;
esac

case "$(uname -s)" in
  Linux) os="linux" ;;
  Darwin) os="darwin" ;;
  *) fail "unsupported operating system: $(uname -s)" ;;
esac
case "$(uname -m)" in
  x86_64 | amd64) arch="x64" ;;
  arm64 | aarch64) arch="arm64" ;;
  *) fail "unsupported architecture: $(uname -m)" ;;
esac
case "${os}-${arch}" in
  linux-x64) target="x86_64-unknown-linux-gnu" ;;
  linux-arm64) target="aarch64-unknown-linux-gnu" ;;
  darwin-x64) target="x86_64-apple-darwin" ;;
  darwin-arm64) target="aarch64-apple-darwin" ;;
  *) fail "unsupported platform: ${os} ${arch}" ;;
esac

ARCHIVE="lizardrs-${VERSION}-${target}.tar.gz"
BASE="${LIZARDRS_DOWNLOAD_BASE:-https://github.com/${REPO}/releases/download/${VERSION}}"
BASE="${BASE%/}"

download "${BASE}/${ARCHIVE}" "$TMP_ROOT/$ARCHIVE"
download "${BASE}/SHA256SUMS.txt" "$TMP_ROOT/SHA256SUMS.txt"

if ! expected="$(awk -v name="$ARCHIVE" '$2 == name || $2 == ("*" name) { print $1; found = 1 } END { exit(found ? 0 : 1) }' "$TMP_ROOT/SHA256SUMS.txt")"; then
  fail "no checksum entry for ${ARCHIVE} in SHA256SUMS.txt"
fi
expected="$(printf '%s' "$expected" | tr '[:upper:]' '[:lower:]')"
if command -v sha256sum >/dev/null 2>&1; then
  actual="$(sha256sum "$TMP_ROOT/$ARCHIVE" | awk '{print $1}')"
elif command -v shasum >/dev/null 2>&1; then
  actual="$(shasum -a 256 "$TMP_ROOT/$ARCHIVE" | awk '{print $1}')"
else
  fail "sha256sum or shasum is required to verify the download"
fi
actual="$(printf '%s' "$actual" | tr '[:upper:]' '[:lower:]')"
[ "$actual" = "$expected" ] || fail "checksum mismatch for ${ARCHIVE}"

tar -xzf "$TMP_ROOT/$ARCHIVE" -C "$TMP_ROOT"
ROOT="$TMP_ROOT/lizardrs-${VERSION}-${target}"
[ -x "$ROOT/bin/lizardrs" ] || fail "archive did not contain bin/lizardrs"
[ -x "$ROOT/bin/lizardrs-bench" ] || fail "archive did not contain bin/lizardrs-bench"

mkdir -p "$INSTALL_DIR"
install -m 755 "$ROOT/bin/lizardrs" "$INSTALL_DIR/lizardrs"
install -m 755 "$ROOT/bin/lizardrs-bench" "$INSTALL_DIR/lizardrs-bench"

if [ "$WITH_LIBRARY" = "1" ]; then
  mkdir -p "$LIB_DIR" "$INCLUDE_DIR"
  install -m 644 "$ROOT/lib/liblizardrs.a" "$LIB_DIR/liblizardrs.a"
  install -m 644 "$ROOT/include/lizardrs.h" "$INCLUDE_DIR/lizardrs.h"
  printf 'Installed static library to %s and header to %s\n' "$LIB_DIR/liblizardrs.a" "$INCLUDE_DIR/lizardrs.h"
fi

printf 'Installed lizardrs and lizardrs-bench to %s\n' "$INSTALL_DIR"
case ":${PATH}:" in
  *":${INSTALL_DIR}:"*) ;;
  *) printf 'Add %s to PATH if it is not already included.\n' "$INSTALL_DIR" ;;
esac
"$INSTALL_DIR/lizardrs" --version >/dev/null 2>&1 || fail "installed binary failed to run"
printf 'Run: %s/lizardrs --help\n' "$INSTALL_DIR"
