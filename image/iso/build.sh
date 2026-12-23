#!/bin/bash
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/../.." && pwd)
CACHE="$ROOT/image/cache"
ARCH="${USELESS_ARCH:-arm64}"
case "$ARCH" in
  arm64|aarch64) ARCH=arm64; PLATFORM=linux/arm64 ;;
  amd64|x86_64) ARCH=amd64; PLATFORM=linux/amd64 ;;
  *) echo "unsupported arch $ARCH" >&2; exit 1 ;;
esac
PAYLOAD="$CACHE/iso-payload-$ARCH"
IMAGE="useless-os:cli-$ARCH"
if [ "$ARCH" = arm64 ] && docker image inspect useless-os:cli >/dev/null 2>&1; then
  IMAGE=useless-os:cli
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

CID=$(docker create --platform "$PLATFORM" "$IMAGE")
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
docker rm -f "$CID" >/dev/null
trap - EXIT

if [ "${GITHUB_ACTIONS:-}" = true ]; then
  rm -f "$CACHE/mind.gguf"
  docker image rm -f "$IMAGE" >/dev/null || true
  docker builder prune -af >/dev/null || true
  df -h
fi

docker build --platform "$PLATFORM" -t "useless-os:iso-builder-$ARCH" -f "$ROOT/image/iso/Dockerfile" "$ROOT/image/iso"

docker run --rm --privileged --platform "$PLATFORM" \
  -e USELESS_ARCH="$ARCH" \
  -v "$ROOT/image/iso/make-iso.sh:/make-iso.sh:ro" \
  -v "$PAYLOAD:/payload:ro" \
  -v "$CACHE:/out" \
  "useless-os:iso-builder-$ARCH" \
  bash /make-iso.sh
