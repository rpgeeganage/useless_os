#!/bin/bash
set -euo pipefail

KIND="${1:?artifact kind}"
CACHE="${2:-image/cache}"

need_file() {
  local path="$1"
  if [ ! -s "$path" ]; then
    echo "missing artifact $path" >&2
    exit 1
  fi
  ls -lh "$path"
}

need_iso_kernel() {
  local iso="$1"
  if command -v xorriso >/dev/null 2>&1; then
    xorriso -indev "$iso" -find /live/vmlinuz >/dev/null
    xorriso -indev "$iso" -find /live/initrd.img >/dev/null
    xorriso -indev "$iso" -find /live/filesystem.squashfs >/dev/null
    return
  fi
  if command -v isoinfo >/dev/null 2>&1; then
    isoinfo -i "$iso" -f | grep -E '(^|/)live/vmlinuz$' >/dev/null
    isoinfo -i "$iso" -f | grep -E '(^|/)live/initrd.img$' >/dev/null
    isoinfo -i "$iso" -f | grep -E '(^|/)live/filesystem.squashfs$' >/dev/null
    return
  fi
  echo "xorriso or isoinfo is required to inspect $iso" >&2
  exit 1
}

case "$KIND" in
  arm64)
    need_file "$CACHE/useless-os-core-arm64.iso"
    need_file "$CACHE/useless-os-core-arm64.img"
    need_iso_kernel "$CACHE/useless-os-core-arm64.iso"
    ;;
  amd64)
    need_file "$CACHE/useless-os-core-amd64.iso"
    need_file "$CACHE/useless-os-core-amd64.img"
    need_iso_kernel "$CACHE/useless-os-core-amd64.iso"
    ;;
  pi)
    need_file "$CACHE/useless-os-core-pi-arm64.img"
    ;;
  *)
    echo "unsupported artifact kind $KIND" >&2
    exit 1
    ;;
esac
