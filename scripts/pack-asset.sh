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

if [ "${USELESS_REQUIRE_MANIFEST:-}" = "1" ]; then
  for key in USELESS_REVISION USELESS_PROFILE USELESS_ARCH USELESS_BINARY_SHA256 USELESS_MODEL_SHA256; do
    eval "value=\${$key:-}"
    if [ -z "$value" ]; then
      echo "missing $key for release manifest" >&2
      exit 1
    fi
  done
fi

if [ -n "${USELESS_REQUIRE_MANIFEST:-}${USELESS_REVISION:-}${USELESS_PROFILE:-}${USELESS_ARCH:-}${USELESS_BINARY_SHA256:-}${USELESS_MODEL_SHA256:-}${USELESS_ARTIFACT_SHA256:-}" ]; then
  ARTIFACT_SHA="${USELESS_ARTIFACT_SHA256:-}"
  if [ -z "$ARTIFACT_SHA" ]; then
    if command -v sha256sum >/dev/null 2>&1; then
      ARTIFACT_SHA=$(sha256sum "$SRC" | awk '{print $1}')
    else
      ARTIFACT_SHA=$(shasum -a 256 "$SRC" | awk '{print $1}')
    fi
  fi
  python3 - "$DIST/$NAME.manifest.json" "$NAME" "$ARTIFACT_SHA" "$DIST" <<'PY'
import hashlib
import json
import os
import sys

manifest_path, name, artifact_sha, dist = sys.argv[1:5]
parts = []
for entry in sorted(os.listdir(dist)):
    if entry.startswith(name + ".gz.part-"):
        path = os.path.join(dist, entry)
        digest = hashlib.sha256()
        with open(path, "rb") as handle:
            for chunk in iter(lambda: handle.read(1024 * 1024), b""):
                digest.update(chunk)
        parts.append({"name": entry, "sha256": digest.hexdigest()})

payload = {
    "revision": os.environ.get("USELESS_REVISION", ""),
    "profile": os.environ.get("USELESS_PROFILE", ""),
    "architecture": os.environ.get("USELESS_ARCH", ""),
    "binary_sha256": os.environ.get("USELESS_BINARY_SHA256", ""),
    "model_sha256": os.environ.get("USELESS_MODEL_SHA256", ""),
    "artifact": name,
    "artifact_sha256": artifact_sha,
    "parts": parts,
}
with open(manifest_path, "w", encoding="utf-8") as handle:
    json.dump(payload, handle, indent=2, sort_keys=True)
    handle.write("\n")
PY
fi

ls -lh "$DIST"
