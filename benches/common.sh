#!/usr/bin/env bash
# Shared paths and tool detection for benchmark scripts. Source this file.

ROOT="$(unset CDPATH; cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
export ROOT

if [ -z "${PYTHON:-}" ]; then
  if [ -x "$ROOT/.venv/bin/python" ]; then
    PYTHON="$ROOT/.venv/bin/python"
  elif [ -x "$ROOT/../lizard/.venv/bin/python" ]; then
    PYTHON="$ROOT/../lizard/.venv/bin/python"
  else
    PYTHON=python3
  fi
fi
export PYTHON

if [ -z "${PYTHONPATH:-}" ] && [ -d "$ROOT/../lizard" ]; then
  PYTHONPATH="$ROOT/../lizard"
fi
export PYTHONPATH="${PYTHONPATH:-}"

BLAZE="${BLAZE:-$(command -v blaze || printf '%s' "$HOME/.cargo/bin/blaze")}"
CARGO="${CARGO:-cargo}"
HYPERFINE="${HYPERFINE:-hyperfine}"
CORPUS="${CORPUS:-$ROOT/src}"
OUT="${OUT:-$ROOT/benches/results}"
CORPORA_DIR="${CORPORA_DIR:-$ROOT/benches/corpora}"
export BLAZE CARGO HYPERFINE CORPUS OUT CORPORA_DIR
