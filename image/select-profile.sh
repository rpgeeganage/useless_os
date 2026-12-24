#!/bin/sh
set -eu

PROFILE="${1:-development}"
TRUSTED_DIR="${USELESS_TRUSTED:-/usr/lib/useless/trusted}"
PROFILE_ROOT="${USELESS_PROFILE_ROOT:-/usr/lib/useless/profiles}"

case "$PROFILE" in
  development|"")
    echo "using development trusted inputs"
    exit 0
    ;;
  bench)
    ;;
  core)
    if [ -f "$PROFILE_ROOT/core/llm.json" ]; then
      cp "$PROFILE_ROOT/core/llm.json" "$TRUSTED_DIR/llm.json"
    fi
    echo "selected core profile inputs before signing"
    exit 0
    ;;
  *)
    echo "unsupported profile $PROFILE" >&2
    exit 1
    ;;
esac

SRC="$PROFILE_ROOT/bench"
if [ ! -f "$SRC/policy.json" ] || [ ! -f "$SRC/prompt.md" ]; then
  echo "bench profile inputs missing under $SRC" >&2
  echo "add profiles/bench/policy.json and profiles/bench/prompt.md before a bench build" >&2
  exit 1
fi

cp "$SRC/policy.json" "$TRUSTED_DIR/policy.json"
cp "$SRC/prompt.md" "$TRUSTED_DIR/prompt.md"
if [ -f "$SRC/llm.json" ]; then
  cp "$SRC/llm.json" "$TRUSTED_DIR/llm.json"
fi
if [ -d "$SRC/skills" ]; then
  rm -rf "$TRUSTED_DIR/skills"
  mkdir -p "$TRUSTED_DIR/skills"
  cp -R "$SRC/skills/." "$TRUSTED_DIR/skills/"
fi

echo "selected bench profile inputs before signing"
