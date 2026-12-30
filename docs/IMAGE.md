# From a Docker image to a bootable device

[Useless OS](../README.md) · [Docs](INDEX.md) · [Docker](DOCKER.md) · [Boot checks](TEST.md#iso-boot) · [Build evidence](RELEASE_READINESS.md#device)

**Which image will the builder actually use?** The ARM64 ISO builder prefers `useless-os:cli`. The Pi builder prefers `useless-os:cli-arm64`. If those tags point to different builds, two devices assembled from the same checkout can run different code.

| Target | Image lookup order | Files under `image/cache/` |
| --- | --- | --- |
| ARM64 EFI | `cli`, then `cli-arm64` | `useless-os-arm64.iso` and `useless-os-arm64.img` |
| x86-64 EFI | `cli-amd64` | `useless-os-amd64.iso` and `useless-os-amd64.img` |
| Raspberry Pi | `cli-arm64`, then `cli` | `useless-os-pi-arm64.img` |
| Core ARM64 EFI | `core`, then `core-arm64` | `useless-os-core-arm64.iso` and `useless-os-core-arm64.img` |
| Core x86-64 EFI | `core-amd64` | `useless-os-core-amd64.iso` and `useless-os-core-amd64.img` |
| Core Raspberry Pi | `core-arm64`, then `core` | `useless-os-core-pi-arm64.img` |

The table omits the common `useless-os:` prefix. A standalone `useless-os:bench` tag is outside those lookups. The following builds target **development**. Check the [profile guide](../profiles/README.md) before attributing a result to bench.

An external agent can [build the files from source](../skills/build-images/SKILL.md) or [download a single verified Core artifact](../skills/download-release/SKILL.md). Start with the [operator guide](AGENT_SETUP.md#prepare-an-image). Both routes stop before flashing or booting.

## 1. Build the appliance image

After boot, the [standalone evaluation guide](EVAL_API.md#standalone-machine) covers exporting results and issuing a read-only token from the operator console.

For Core, [build the weight-free image](DOCKER.md#build-core) and set `USELESS_CORE=1` in the disk builder. For x86-64 Core, use `linux/amd64` and tag it `useless-os:core-amd64`. Skip the Local commands in this section.

For Local, [download and verify the GGUF](DOCKER.md#build) in the checkout you intend to build. The scripts copy binaries, prompt, policy, manifest and skills from a container. The model comes from the checkout's `image/cache/mind.gguf`. Use a clean build area to avoid mixing old payload files with new ones.

Run the command for your target architecture. The ARM64 example assigns both local tags to the same build. Check for existing tags you need to keep before replacing them.

```sh
docker build --platform linux/arm64 -f image/Dockerfile \
  --build-arg USELESS_REVISION="$(git rev-parse HEAD)" \
  -t useless-os:cli -t useless-os:cli-arm64 .
docker image inspect --format '{{.Id}} {{.Architecture}} {{json .Config.Labels}}' \
  useless-os:cli useless-os:cli-arm64
```

```sh
docker build --platform linux/amd64 -f image/Dockerfile \
  --build-arg USELESS_REVISION="$(git rev-parse HEAD)" \
  -t useless-os:cli-amd64 .
```

A revision label records the supplied commit ID. Record local changes separately. Complete the [appliance checks](TEST.md#2-docker-appliance-checks) before packaging.

## 2. Move or publish the Docker image

For an offline transfer, save an unused archive name and record its digest. Load the archive on a compatible host after verifying it.

```sh
docker save -o useless-os-cli-arm64.tar useless-os:cli-arm64
shasum -a 256 useless-os-cli-arm64.tar
```

```sh
docker load -i useless-os-cli-arm64.tar
```

For a registry, use a repository you control, a new version and an explicit architecture. Record the pushed digest with the test results. Check the [recorded build and device results](RELEASE_READINESS.md#device) for that revision. An existing release tag belongs to its original build.

## 3. Build the bootable ISO and VM disk

[The ISO builder](../image/iso/build.sh) and [Pi builder](../image/pi/build.sh) run privileged containers and mount the project cache. Use an isolated build host with enough free space for the root filesystem, model, compressed filesystem and disk images. Choose the command for your target.

```sh
USELESS_ARCH=arm64 bash image/iso/build.sh
USELESS_ARCH=amd64 bash image/iso/build.sh
```

For Core, use the matching architecture with the Core flag. These images omit the engine and weights.

```sh
USELESS_CORE=1 USELESS_ARCH=arm64 bash image/iso/build.sh
USELESS_CORE=1 USELESS_ARCH=amd64 bash image/iso/build.sh
```

QEMU boot of the rebuilt Core ARM64 and amd64 ISOs is recorded in [the verification record](RELEASE_READINESS.md). Naming a hardware target is a later stage.

Each ISO build rewrites `image/cache/SHA256SUMS`. Keep that file with the matching outputs before building the next architecture. Its paths refer to the builder's `/out` directory.

- **Live ISO** · EFI loads GRUB and the live kernel. Expect a fresh live session after reboot.
- **VM disk** · Attach the raw `.img` as a writable virtio disk. The [generated boot configuration](../image/iso/make-iso.sh) expects `/dev/vda2` for the root partition. Use a copy for persistence tests.

The owner, web and tty1 console services run as `useless`. The owner initializes a fresh device and boots it. The web service and tty1 console depend on the owner. `useless` stays a locked service account. The serial console opens a local `operator` login. The first serial connection asks you to set an operator password. That password is not a caller passphrase. There is still no factory caller passphrase. From that shell, store a caller passphrase with `sudo -u useless /usr/local/bin/useless --home /var/lib/useless do secret.ask auth`, then enroll with `sudo -u useless /usr/local/bin/useless --home /var/lib/useless enroll NAME`. Service startup allows 900 seconds. The listener uses `0.0.0.0:8787` and protected routes require authentication. Check [the QEMU walkthrough](TEST.md#iso-boot) for public discovery, login and persistence tests.

## 4. Build the Raspberry Pi image

Choose the first command for Local or the second for Core. Each build writes its own image and replaces the shared `SHA256SUMS.pi` file.

```sh
bash image/pi/build.sh
USELESS_CORE=1 bash image/pi/build.sh
```

The Core Pi image has no engine and no weights. Physical Pi boot is a later stage and stays unverified. A 23 Dec development Pi image produced no QEMU serial output on `raspi3b` or `raspi4b`.

Keep `SHA256SUMS.pi` with the Pi image. The [generated kernel arguments](../image/pi/make-pi.sh) select `/dev/mmcblk0p2`, so use a spare SD card for the first trial. Start with an 8 GB Pi 4 or 5 and record the board, RAM, storage and cooling. [Run the Pi checks](TEST.md#pi-boot) before claiming hardware support.

## 5. Release tags

[Release ISO](../.github/workflows/release.yml) runs on pushes to `main`, matching tag pushes and manual dispatch. A merge to `main` builds and uploads the Core artifacts. A tag push also publishes the release. Leave `rebuild_tag` empty on a branch dispatch to exercise the build without publishing.

If a tag's original workflow failed before creating a release, dispatch a corrected version of **Release ISO** with `rebuild_tag` set to the existing tag name. This publishes a release. The workflow resolves the tag to one commit and checks out that commit for tests and every build. The Actions run identifies the workflow revision. The source commit in the manifests identifies the tagged product.

1. The reusable [check workflow](../.github/workflows/check.yml) tests the revision on Linux and macOS. Cargo artifacts are cached between runs.
2. The changelog job writes `CHANGELOG.release.md`. Native jobs build the Core ARM64 and x86-64 Docker images from [Dockerfile.core](../image/Dockerfile.core). Those images omit the engine and weights. Each image is checked with `disk.read`, pushed to GHCR as `core-arm64` or `core-amd64` plus a commit tag, and reused for the matching bootable images. Docker layers, the shared ARM64 Core image, Debian apt archives and debootstrap package caches are reused between runs.
3. The workflow checks that each Core ISO contains `/live/vmlinuz`, `/live/initrd.img` and `/live/filesystem.squashfs`. [The packer](../scripts/pack-asset.sh) gzips each file, splits it into `1900M` parts and appends part checksums to `SHA256SUMS`. The Actions artifact names stay `arm64`, `amd64` and `pi`. The packed files are `useless-os-core-arm64.tar`, `useless-os-core-arm64.iso`, `useless-os-core-arm64.img`, `useless-os-core-amd64.tar`, `useless-os-core-amd64.iso`, `useless-os-core-amd64.img` and `useless-os-core-pi-arm64.img`.
4. Each packed file gets a required manifest with the commit, `core` profile, architecture, binary digest and `model_sha256` of `none`.
5. For a tag, the workflow reserves a draft after the tests pass. Each build checks its own manifests and uploads its files to the draft. A separate job downloads the staged files, verifies the full set, rechecks the tag, adds `SHA256SUMS` and publishes. It then tags the released x86-64 and ARM64 Core images in GHCR with the release tag, and with `latest` when GitHub marks the release as latest. This path uses the registry digest for the shared ARM64 image and requires no Actions artifact storage. Branch builds still use Actions artifacts.

Local images with the Qwen pack stay a separate local build. The GitHub release path ships Core. Load a packed Docker archive with `docker load -i useless-os-core-arm64.tar` after assembling and checking its parts.

Publish the experimental Core artifacts after the release workflow's build and artifact checks pass. Run the [live model evaluation](EVALUATION.md) separately and record its results when available.

### Verify what was packaged

The packer writes a manifest per artifact when `USELESS_REQUIRE_MANIFEST=1` and `USELESS_REVISION`, `USELESS_PROFILE`, `USELESS_ARCH`, `USELESS_BINARY_SHA256` and `USELESS_MODEL_SHA256` are set. The packer computes the original file's digest if `USELESS_ARTIFACT_SHA256` is unset. Both publishing paths invoke `--release-set` before publication. That check requires all seven Core artifacts, matching architecture, `profile=core`, `model_sha256=none` and one revision. `--require` still checks a single family download. The separate manual publisher for stored Actions artifacts also resolves the tag and the selected build run to the same commit before drafting.

These names are not interchangeable. `USELESS_PROFILE` on [Dockerfile.core](../image/Dockerfile.core) defaults to `development` and selects signed policy inputs. Core driver mode comes from `image/llm.core.json` (`driver: none`). The release packer writes `profile=core` on the artifact manifest. [check-core-docker-image.sh](../scripts/check-core-docker-image.sh) currently accepts any nonempty `useless.profile` label. A passing manifest check does not prove the Docker label, the selected policy, or a published artifact. Those labels remain unverified until a named image is inspected.

On a clean download of one matching family, verify the manifest against the intended revision, profile and architecture. This example assumes a Core ARM64 build from the current commit in `dist/`.

```sh
python3 scripts/check_release_manifest.py dist --require \
  --revision "$(git rev-parse HEAD)" --profile core --architecture arm64
```

[The checker](../scripts/check_release_manifest.py) verifies the listed parts and compares supplied expectations. For a combined download, run `--release-set`. Confirm all expected artifacts are present. For a full release download with its combined checksum file, run the following in the download directory. Stop on any mismatch. Use an empty output directory or unused file names.

```sh
shasum -a 256 -c SHA256SUMS
cat useless-os-core-arm64.iso.gz.part-* > useless-os-core-arm64.iso.gz
gzip -dc useless-os-core-arm64.iso.gz > useless-os-core-arm64.iso
shasum -a 256 useless-os-core-arm64.iso
```

Compare the last digest with the original artifact's `artifact_sha256` from a trusted manifest. Keep checksums for the compressed parts distinct from the digest of the assembled ISO.

## 6. License and secrets

Read the [license](../LICENSE) before distributing an image. Keep owner keys, credentials, device signatures and test homes out of build contexts and release archives. A fresh device creates its own signing identity. Follow [backup and restore](STATE.md#backup-and-restore) to recover an existing one.
