#!/bin/bash
set -euo pipefail

IMAGE="${1:?docker image}"
PLATFORM="${2:?platform}"
REVISION="${3:?revision}"

inspect() {
  docker image inspect --format "$1" "$IMAGE"
}

OS=$(inspect '{{.Os}}')
ARCH=$(inspect '{{.Architecture}}')
LABEL_REV=$(inspect '{{index .Config.Labels "org.opencontainers.image.revision"}}')
LABEL_PROFILE=$(inspect '{{index .Config.Labels "useless.profile"}}')
LABEL_MODEL=$(inspect '{{index .Config.Labels "useless.model"}}')
WANT_ARCH="${PLATFORM#linux/}"

if [ "$OS" != linux ] || [ "$ARCH" != "$WANT_ARCH" ]; then
  echo "wrong platform for $IMAGE: ${OS}/${ARCH} != ${PLATFORM}" >&2
  exit 1
fi
if [ "$LABEL_REV" != "$REVISION" ]; then
  echo "wrong revision for $IMAGE: ${LABEL_REV} != ${REVISION}" >&2
  exit 1
fi
if [ "$LABEL_MODEL" != none ]; then
  echo "Core image $IMAGE still names a model: ${LABEL_MODEL}" >&2
  exit 1
fi
if [ -z "$LABEL_PROFILE" ]; then
  echo "Core image $IMAGE is missing a profile label" >&2
  exit 1
fi

docker run --rm --platform "$PLATFORM" "$IMAGE" do disk.read >/dev/null
echo "core docker image ok $IMAGE $PLATFORM $REVISION"
