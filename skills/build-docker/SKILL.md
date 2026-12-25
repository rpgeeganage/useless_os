---
name: build-docker
description: Build a Useless OS Core, Local or bench Docker image for ARM64 or amd64 from reviewed source, without provisioning a device.
---

# Build an image from a commit

Use [installation](../installation/SKILL.md) for an authorized Core build with a new running device. Use [pull-core](../pull-core/SKILL.md) for prebuilt Core. This route produces a local image only.

Confirm Docker and network access, available space, target `ARCH` (`arm64` or `amd64`), `FLAVOR` (`core`, `local` or `bench`) and the approved full Git commit `REVISION`. Use a fresh dedicated checkout without credentials or unrelated ignored files. Check `python3 -B scripts/agent_setup.py plan` for a local Linux engine. Prefer a matching native host, or confirm emulation support separately.

| Flavor | Build inputs | Policy and model labels |
| --- | --- | --- |
| `core` | [Core Dockerfile](../../image/Dockerfile.core) | `development`, `none` |
| `local` | [Local Dockerfile](../../image/Dockerfile) and pinned GGUF | `development`, `Qwen3-4B-Instruct-2507-Q4_K_M` |
| `bench` | Same as Local with the [bench inputs](../../profiles/README.md) | `bench`, same model as Local |

For Local or bench only, follow the [model download and checksum steps](../../docs/DOCKER.md#build) in this checkout. Confirm the model download is authorized. Stop if the pin fails. Keep the build cache empty apart from the verified model. Never send secrets to a Docker builder.

Set `IMAGE` to an unused local tag such as `useless-os:core-arm64`. For [disk packaging](../build-images/SKILL.md) use its exact tag table on a dedicated builder. Check that `docker image ls --all` shows no conflicting tag. Stop on any Docker error.

```bash
set -eu
test "$(git rev-parse HEAD)" = "$REVISION"
changes=$(git status --porcelain)
test -z "$changes"
case "$ARCH" in arm64|amd64) ;; *) exit 1 ;; esac
POLICY=development
case "$FLAVOR" in
  core) FILE=image/Dockerfile.core ;;
  local) FILE=image/Dockerfile ;;
  bench) FILE=image/Dockerfile; POLICY=bench ;;
  *) exit 1 ;;
esac
test -n "$IMAGE"
existing=$(docker image ls --all --quiet "$IMAGE")
test -z "$existing"
docker build --platform "linux/$ARCH" -f "$FILE" \
  --build-arg "USELESS_PROFILE=$POLICY" --build-arg "USELESS_REVISION=$REVISION" \
  --tag "$IMAGE" .
docker image inspect "$IMAGE" --format '{{.Id}} {{.Os}}/{{.Architecture}} {{json .Config.Labels}}'
```

Require the selected Linux architecture, `org.opencontainers.image.revision` equal to the reviewed commit and matching `useless.profile` and `useless.model` from the table. Report the image ID, tag, revision and checks. If authorized to run Core, use `bash scripts/check-core-docker-image.sh "$IMAGE" "linux/$ARCH" "$REVISION"` for a disposable smoke test. For Local or bench, follow [appliance checks](../../docs/TEST.md#2-docker-appliance-checks) only within the requested scope. Building alone proves neither boot nor inference.
