#!/bin/bash
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/../.." && pwd)
CACHE="$ROOT/image/cache"
PAYLOAD="$CACHE/pi-payload"
IMAGE=useless-os:cli
if docker image inspect useless-os:cli-arm64 >/dev/null 2>&1; then
  IMAGE=useless-os:cli-arm64
fi

mkdir -p "$CACHE" "$PAYLOAD/skills"

if [ ! -f "$CACHE/mind.gguf" ]; then
  echo "missing $CACHE/mind.gguf" >&2
  exit 1
fi

if ! docker image inspect "$IMAGE" >/dev/null 2>&1; then
  echo "build $IMAGE first" >&2
  exit 1
fi

CID=$(docker create --platform linux/arm64 "$IMAGE")
cleanup() { docker rm -f "$CID" >/dev/null 2>&1 || true; }
trap cleanup EXIT

docker cp "$CID:/usr/local/bin/useless" "$PAYLOAD/useless"
docker cp "$CID:/usr/lib/useless/bin/llama-cli" "$PAYLOAD/llama-cli"
docker cp "$CID:/usr/lib/useless/bin/llama-server" "$PAYLOAD/llama-server"
docker cp "$CID:/usr/lib/useless/trusted/prompt.md" "$PAYLOAD/prompt.md"
docker cp "$CID:/usr/lib/useless/trusted/policy.json" "$PAYLOAD/policy.json"
docker cp "$CID:/usr/lib/useless/trusted/llm.json" "$PAYLOAD/llm.json"
docker cp "$CID:/usr/lib/useless/trusted/skills/." "$PAYLOAD/skills/"
cp "$CACHE/mind.gguf" "$PAYLOAD/mind.gguf"

docker build --platform linux/arm64 -t useless-os:pi-builder -f "$ROOT/image/pi/Dockerfile" "$ROOT/image/pi"

docker run --rm --privileged --platform linux/arm64 \
  -v "$ROOT/image/pi/make-pi.sh:/make-pi.sh:ro" \
  -v "$PAYLOAD:/payload:ro" \
  -v "$CACHE:/out" \
  useless-os:pi-builder \
  bash /make-pi.sh
