#!/bin/sh
set -eu

HOME_DIR="${USELESS_HOME:-/var/lib/useless}"
TRUSTED_DIR="${USELESS_TRUSTED:-/usr/lib/useless/trusted}"

mkdir -p "$HOME_DIR"

if [ ! -f "$HOME_DIR/config.json" ]; then
  useless --home "$HOME_DIR" --trusted "$TRUSTED_DIR" init
fi

useless --home "$HOME_DIR" boot

if [ "$#" -gt 0 ]; then
  exec useless --home "$HOME_DIR" "$@"
fi

exec useless --home "$HOME_DIR" console
