#!/bin/bash
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"

TAG=${1:-}
if [ -z "$TAG" ]; then
  TAG=$(git describe --tags --exact-match 2>/dev/null || git describe --tags --abbrev=0 2>/dev/null || true)
fi
if [ -z "$TAG" ]; then
  TAG="unreleased"
fi

PREV=$(git describe --tags --abbrev=0 --exclude "$TAG" "$TAG" 2>/dev/null || true)
RANGE="HEAD"
if [ -n "$PREV" ]; then
  RANGE="${PREV}..HEAD"
fi
if git rev-parse -q --verify "$TAG" >/dev/null 2>&1; then
  if [ -n "$PREV" ]; then
    RANGE="${PREV}..${TAG}"
  else
    RANGE="$TAG"
  fi
fi

DATE=$(date -u +%Y-%m-%d)
REPO=$(git remote get-url origin 2>/dev/null | sed -E 's#.*github.com[:/]##; s#\.git$##' || true)

echo "# Changelog"
echo
echo "## ${TAG} - ${DATE}"
echo
if [ -n "$PREV" ] && [ -n "$REPO" ]; then
  echo "Compare: https://github.com/${REPO}/compare/${PREV}...${TAG}"
  echo
fi

print_group() {
  local title=$1
  local pattern=$2
  local lines
  lines=$(git log --pretty=format:'%s' "$RANGE" | grep -E "$pattern" || true)
  if [ -n "$lines" ]; then
    echo "### ${title}"
    echo
    echo "$lines" | sed 's/^/- /'
    echo
  fi
}

print_group "Features" '^feat(\(|:|!)'
print_group "Fixes" '^fix(\(|:|!)'
print_group "Docs" '^docs(\(|:|!)'
OTHER=$(git log --pretty=format:'%s' "$RANGE" | grep -Ev '^(feat|fix|docs)(\(|:|!)' || true)
if [ -n "$OTHER" ]; then
  echo "### Other"
  echo
  echo "$OTHER" | sed 's/^/- /'
  echo
fi
