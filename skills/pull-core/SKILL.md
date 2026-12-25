---
name: pull-core
description: Pull a prebuilt Useless OS Core image from GHCR by digest and check the target platform and revision without starting a container.
---

# Pull a specific Core image

Use the [official package](https://github.com/rpgeeganage/useless_os/pkgs/container/useless_os). For a tar file use [download-release](../download-release/SKILL.md). For a model or restricted bench profile use [build-docker](../build-docker/SKILL.md).

Confirm local Docker access, network use, `ARCH` (`amd64` or `arm64`) and the expected full commit `REVISION`. Check `python3 -B scripts/agent_setup.py plan` for a local Linux engine. Choose the operator's published version tag or `core-<full-commit>-<arch>` if available. Resolve a moving tag once. Never silently switch to another tag.

```sh
set -eu
REPOSITORY=ghcr.io/rpgeeganage/useless_os
docker buildx imagetools inspect "$REPOSITORY:$TAG"
```

Record the top-level digest and check the requested platform if the manifest lists platforms. Set `DIGEST` to the full `sha256:` value with 64 hex digits. Require an exact match if the operator supplied a pin. If Docker Buildx is unavailable, use a trusted digest supplied by the operator. Pull by digest to leave existing tags in place.

```sh
set -eu
REPOSITORY=ghcr.io/rpgeeganage/useless_os
REF="$REPOSITORY@$DIGEST"
docker pull --platform "linux/$ARCH" "$REF"
docker image inspect "$REF" --format '{{.Id}} {{.Os}}/{{.Architecture}} {{json .Config.Labels}} {{json .RepoDigests}}'
```

Require the digest in `RepoDigests`, `linux/$ARCH`, `org.opencontainers.image.revision` equal to `REVISION`, `useless.profile=development` and `useless.model=none`. Stop on a mismatch. Report the immutable reference, image ID, target, labels and checks performed. Metadata alone cannot establish boot.

Only if authorized to execute this image on a compatible engine, run `bash scripts/check-core-docker-image.sh "$REF" "linux/$ARCH" "$REVISION"`. It launches a disposable container for `disk.read`. Do not start a service, create persistent volumes or publish ports as part of a pull.
