#!/bin/bash
set -euo pipefail

IMAGE="${1:?docker image}"
PLATFORM="${2:-}"
CID=$(if [ -n "$PLATFORM" ]; then docker create --platform "$PLATFORM" "$IMAGE"; else docker create "$IMAGE"; fi)
cleanup() { docker rm -f "$CID" >/dev/null 2>&1 || true; }
trap cleanup EXIT
TMP=$(mktemp)
docker cp "$CID:/usr/local/bin/useless" "$TMP"
if command -v sha256sum >/dev/null 2>&1; then
  sha256sum "$TMP" | awk '{print $1}'
else
  shasum -a 256 "$TMP" | awk '{print $1}'
fi
rm -f "$TMP"
