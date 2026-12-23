#!/bin/bash
set -euo pipefail

SRC="${1:?source image}"
DIST="${2:?dist dir}"
NAME=$(basename "$SRC")

mkdir -p "$DIST"
gzip -c "$SRC" > "$DIST/$NAME.gz"
split -b 1900M -d -a 2 "$DIST/$NAME.gz" "$DIST/$NAME.gz.part-"
rm -f "$DIST/$NAME.gz"
(
  cd "$DIST"
  sha256sum "$NAME.gz.part-"* >> SHA256SUMS
)
ls -lh "$DIST"
