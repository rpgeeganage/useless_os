---
name: build-images
description: Package Useless OS Core or Local as an EFI ISO plus raw VM disk for ARM64 or amd64, or as a Raspberry Pi ARM64 disk on an authorized isolated builder.
---

# Build bootable files

For prebuilt Core files use [download-release](../download-release/SKILL.md). For a source build confirm Core or Local, architecture, intended output and the full reviewed commit. The ISO builder also writes the matching VM disk. The Pi builder writes only a raw disk. Use development policy. Bench packaging is outside this workflow.

**Stop before privileged work unless authorized.** Both builders run privileged Docker containers with writable cache mounts. Use a dedicated isolated build host with a clean local Docker engine, network access and room for the payload, root filesystem, compressed image and disks. A shared workstation or an existing CI job needs a separate build environment. Keep `GITHUB_ACTIONS` unset on this dedicated host. Use a fresh checkout and cache. The builders reuse payload directories, overwrite checksums and may reuse builder images.

1. Follow [build-docker](../build-docker/SKILL.md) on that host. Check the source commit, image ID, architecture and model. Local also needs the matching verified `image/cache/mind.gguf`. Core omits weights.
2. Set `CORE=1` for Core or `CORE=0` for Local. Set `ARCH` to `arm64` or `amd64`. Confirm the matching tag exists. If an ARM64 alias also exists it must point to the same image ID. Stop on a conflict. [ISO](../../image/iso/build.sh) prefers the short tag, [Pi](../../image/pi/build.sh) prefers the architecture suffix.

| Target | Core tag | Local tag | Aliases to check |
| --- | --- | --- | --- |
| ARM64 EFI or Pi | `useless-os:core-arm64` | `useless-os:cli-arm64` | `useless-os:core` or `useless-os:cli` respectively |
| amd64 EFI | `useless-os:core-amd64` | `useless-os:cli-amd64` | None |

3. Choose exactly one command. Require a fresh cache with no earlier payloads, disk outputs or checksum files. Stop on any failure.

For EFI and VM use

```sh
set -eu
case "$CORE" in 0|1) ;; *) exit 1 ;; esac
case "$ARCH" in arm64|amd64) ;; *) exit 1 ;; esac
USELESS_CORE="$CORE" USELESS_ARCH="$ARCH" bash image/iso/build.sh
```

For a Pi disk require ARM64 and use

```sh
set -eu
case "$CORE" in 0|1) ;; *) exit 1 ;; esac
test "$ARCH" = arm64
USELESS_CORE="$CORE" bash image/pi/build.sh
```

4. Check the [expected filenames](../../docs/IMAGE.md) and nonzero sizes. For Core set `KIND` to `arm64` or `amd64` for EFI, or `pi` for the Pi disk, then run `bash scripts/check-core-boot-artifacts.sh "$KIND" image/cache`. EFI inspection requires `xorriso` or `isoinfo`. For each expected file compute `shasum -a 256 "image/cache/$FILENAME"` and compare with its exact `/out/` entry in `image/cache/SHA256SUMS` or `image/cache/SHA256SUMS.pi`. Save the matching checksums before any later build.

Report paths, sizes, SHA-256 values, source image ID, revision and checks run. File checks leave [boot and persistence](../../docs/TEST.md#iso-boot) unverified. Physical Pi boot remains unverified. Leave flashing, mounting, booting and deployment to the operator.
