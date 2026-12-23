# Publish Useless OS as an image

This cut ships as a Debian 13 Docker image and can also build a bootable ARM64 ISO, an x86_64 ISO, matching VM disks, and a Raspberry Pi ARM64 image. The machine underneath stays Debian. User land handles every user request. The images start the same `useless` console.

```mermaid
flowchart LR
  GGUF["Qwen GGUF cache"] --> Docker["Docker CLI image"]
  Docker --> ARM["ARM64 ISO and VM disk"]
  Docker --> X86["x86_64 ISO and VM disk"]
  Docker --> Pi["Raspberry Pi image"]
  ARM --> Release["GitHub release parts"]
  X86 --> Release
  Pi --> Release
```

The published tag on `main` is `v0.0.3`. That tag does not include this working tree. Distinguish a release tag from the current checkout. This working tree is not a supported release.

## 1. Build the appliance image

```sh
mkdir -p image/cache
curl -L --fail -o image/cache/mind.gguf \
  https://huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF/resolve/main/Qwen3-4B-Instruct-2507-Q4_K_M.gguf
shasum -a 256 image/cache/mind.gguf
docker build --platform linux/arm64 -f image/Dockerfile -t useless-os:cli .
```

The expected GGUF SHA-256 is:

```text
3605803b982cb64aead44f6c1b2ae36e3acdb41d8e46c8a94c6533bc4c67e597
```

Do not commit the GGUF. The image build checks that hash.

Smoke the image before you publish it. See [Test](TEST.md).

## 2. Publish the Docker image

Tag the local image for the registry you own. Replace the registry, name, and version.

```sh
docker tag useless-os:cli ghcr.io/OWNER/useless-os:cli
docker tag useless-os:cli ghcr.io/OWNER/useless-os:0.0.3
docker push ghcr.io/OWNER/useless-os:cli
docker push ghcr.io/OWNER/useless-os:0.0.3
```

A consumer then runs:

```sh
docker pull ghcr.io/OWNER/useless-os:cli
docker run --rm -it --platform linux/arm64 --memory 8g ghcr.io/OWNER/useless-os:cli
```

The image is large because it contains the Qwen GGUF. Publish only after the hash check and the Docker smoke in [Test](TEST.md) succeed.

To move the image without a registry:

```sh
docker save useless-os:cli | gzip > useless-os-cli-arm64.tar.gz
```

Load it on another ARM64 Docker host with `docker load`.

## 3. Build the bootable ISO and VM disk

Build the matching CLI image first, then:

```sh
USELESS_ARCH=arm64 bash image/iso/build.sh
USELESS_ARCH=amd64 bash image/iso/build.sh
```

That writes:

- `image/cache/useless-os-arm64.iso`
- `image/cache/useless-os-arm64.img`
- `image/cache/useless-os-amd64.iso`
- `image/cache/useless-os-amd64.img`
- `image/cache/SHA256SUMS`

The ISO is a live EFI image. GRUB searches the ISO for `/live/vmlinuz` before it loads the kernel. The `.img` file is a persistent VM disk. Both keep Debian underneath, start the resident owner, start the agent console on tty1, and serve the web console on port 8787. The first boot hashes and copies the local model, so the owner service waits up to 15 minutes before systemd treats start as failed. The ISO installs `espeak-ng`, `python3`, `nodejs`, and NetworkManager. First boot has no factory caller passphrase. Enrollment stays local.

The intended bench default is a private bind. Authentication stays required even behind a loopback TLS terminator. The current ISO and Pi images still set `USELESS_WEB_LISTEN=0.0.0.0:8787`, so that public listener requires authentication immediately. Set the first passphrase on the tty1 console, then open the web page. Advertise only a configured authenticated HTTPS endpoint off the device. This page does not change host networking.

The rebuilt ARM64 ISO booted in QEMU on this Mac. That boot used an earlier image. x86_64 ISO boot is still a separate check. Current-tree ISO, VM, and Pi rebuilds are UNRUN in this pass.

On this Mac, boot the ARM64 ISO with QEMU. The live check is in [Test](TEST.md#iso-boot).

```sh
mkdir -p /tmp/useless-iso-boot
cp /opt/homebrew/share/qemu/edk2-aarch64-vars.fd /tmp/useless-iso-boot/vars.fd
qemu-system-aarch64 \
  -machine virt,accel=hvf,gic-version=3 \
  -cpu host \
  -m 8192 \
  -smp 4 \
  -drive if=pflash,format=raw,readonly=on,file=/opt/homebrew/share/qemu/edk2-aarch64-code.fd \
  -drive if=pflash,format=raw,file=/tmp/useless-iso-boot/vars.fd \
  -drive if=none,id=cd0,format=raw,readonly=on,file=image/cache/useless-os-arm64.iso \
  -device virtio-scsi-pci,id=scsi \
  -device scsi-cd,drive=cd0 \
  -netdev user,id=n1,hostfwd=tcp:127.0.0.1:18787-:8787 \
  -device virtio-net-pci,netdev=n1 \
  -device virtio-rng-pci \
  -nographic \
  -serial mon:stdio
```

Then confirm `http://127.0.0.1:18787/api/hello`.

## 4. Build the Raspberry Pi image

```sh
bash image/pi/build.sh
```

That writes `image/cache/useless-os-pi-arm64.img`. Flash it to a Pi 4 or Pi 5 SD card or USB disk. The Pi image uses Raspberry Pi firmware, `espeak-ng`, NetworkManager, and the same owning console. An 8 GB Pi is the realistic local 4B mind floor and the full feature rank. A smaller Pi still boots. Boot then limits later feature ranks. After the owner starts, open `http://<pi-address>:8787` and confirm `/api/hello`. Booting that image on a Pi is still a separate check. The Pi image on disk is older than this later cut. See [Test](TEST.md#pi-boot).

## 5. Release tags

Push a version tag to build and publish automatically:

```sh
git tag v0.0.3
git push origin v0.0.3
```

`.github/workflows/release.yml` then:

1. Runs the read-only check workflow on the same revision
2. Generates `CHANGELOG.md` from the commits since the previous tag
3. Builds the ARM64 ISO and VM disk on `ubuntu-24.04-arm`
4. Builds the x86_64 ISO and VM disk on `ubuntu-latest`
5. Builds the Raspberry Pi image on `ubuntu-24.04-arm`
6. Creates a GitHub release with the changelog and the image parts

A failed check prevents the image jobs for that revision. Artifact names stay `arm64`, `amd64`, and `pi`. Hosted CI for this working tree is UNRUN.

The x86_64 runner must keep several gigabytes free while the live filesystem, squashfs, ISO, and VM disk exist together. The workflow removes large unused toolchains, deletes the CLI image and model cache after the payload is copied, and stops before `xorriso` if free space is short. The publish job uploads one image family at a time so the runner does not hold every artifact at once.

GitHub release files must stay under 2 GiB, so the workflow gzips the images and splits them into parts. Reassemble with:

```sh
cat useless-os-arm64.iso.gz.part-* > useless-os-arm64.iso.gz
gunzip useless-os-arm64.iso.gz
```

`workflow_dispatch` on `Release ISO` builds the same artifacts without creating a release. If the images built and publish failed, run `Publish release artifacts` with that run id and tag.

When `USELESS_REVISION`, `USELESS_PROFILE`, `USELESS_ARCH`, or digest environment values are set, `scripts/pack-asset.sh` writes a manifest beside the split parts. `scripts/check_release_manifest.py` checks revision, profile, architecture, parts, and checksums offline. `Publish release artifacts` requires that checker before publish. A missing manifest or a mismatch fails before publication. Existing published assets stay unchanged.

Restore onto a disposable target with the last known good image and a fresh unused home. Copy the backup into that home, boot, and confirm authentication before serving callers. Never reset credentials silently. Keep release credentials outside the image and the repository.

## 6. License and secrets

The project is free to use for non-commercial purposes. Ruwan Geeganage retains all rights. See `LICENSE`. Do not put API keys, owner keys, or `bundle.sig` from a development home into a published image. The Docker entrypoint creates a fresh owner key on first start.
