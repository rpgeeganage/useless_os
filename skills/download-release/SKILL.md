---
name: download-release
description: Download and verify one Useless OS Core ISO, VM disk, Raspberry Pi disk or Docker archive from a specified GitHub release without starting it.
---

# Get one verified Core artifact

Use this on the client with Git, the GitHub CLI and Python 3.12+. Keep the reviewed client checkout in place even if the requested release is older. For a registry reference use [pull-core](../pull-core/SKILL.md).

1. Confirm the requested stable tag (`vX.Y.Z`), its full expected 40-character commit, target and permission to download. For “latest”, look up the current stable tag once and record it. Keep that tag throughout. Check the [official releases](https://github.com/rpgeeganage/useless_os/releases). Never copy a revision from the downloaded manifest as the expected value.
2. Set `TAG` and pick exactly one `ARTIFACT` from the table. A Pi manifest says `pi` even though the CPU is ARM64. Only Core is published here.

| Purpose | ARM64 | x86-64 |
| --- | --- | --- |
| Live EFI | `useless-os-core-arm64.iso` | `useless-os-core-amd64.iso` |
| Raw VM disk | `useless-os-core-arm64.img` | `useless-os-core-amd64.img` |
| Docker archive | `useless-os-core-arm64.tar` | `useless-os-core-amd64.tar` |
| Raspberry Pi | `useless-os-core-pi-arm64.img` | Unsupported |

Inspect the pinned release before downloading. For an annotated tag use the peeled `^{}` commit line. For a lightweight tag use its single commit. Stop if it differs from the reviewed `REVISION`, the tag is ambiguous, the release is a draft or prerelease, or a digest is absent.

```sh
set -eu
REPO=rpgeeganage/useless_os
git ls-remote --tags "https://github.com/$REPO.git" "refs/tags/$TAG" "refs/tags/$TAG^{}"
gh release view "$TAG" --repo "$REPO" --json tagName,isDraft,isPrerelease,assets \
  --jq '.tagName, .isDraft, .isPrerelease, (.assets[] | [.name, .size, .digest] | @tsv)'
```

Set `MANIFEST_SHA256` to the 64 hex digits of the exact `$ARTIFACT.manifest.json` asset digest from the trusted release metadata. If the operator gave an independent pin, require that it matches. Check space for two copies of the compressed parts and the expanded file. Use a new private directory on a filesystem with hard links, outside the source tree. Run from the checkout root.

```sh
set -eu
REPO=rpgeeganage/useless_os
DIR=$(mktemp -d)
printf 'Download directory %s\n' "$DIR"
gh release download "$TAG" --repo "$REPO" --dir "$DIR" \
  --pattern "$ARTIFACT.manifest.json" --pattern "$ARTIFACT.gz.part-??"
python3 -B scripts/assemble_core.py "$DIR" --artifact "$ARTIFACT" \
  --revision "$REVISION" --manifest-sha256 "$MANIFEST_SHA256"
```

The [offline assembler](../../scripts/assemble_core.py) checks the pinned manifest, metadata, ordered parts, part hashes and expanded file hash. It limits compressed and expanded data to 16 GiB each. On failure, report the directory and error. Never reuse a partial directory. On success, return the result JSON, tag and manifest digest. A system temporary directory can be cleared on reboot. Arrange a durable unused destination if requested.

Checksums establish agreement with the selected metadata. They cannot independently authenticate the publisher or demonstrate boot. Stop before loading an archive, mounting, booting or flashing anything.
