# Publish Useless OS as an image

This cut ships as a Debian 13 ARM64 Docker image and can also build a bootable ARM64 ISO plus a VM disk. The machine underneath stays Debian. User land handles every user request. The ISO starts the same `useless` console.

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
docker tag useless-os:cli ghcr.io/OWNER/useless-os:0.1.0
docker push ghcr.io/OWNER/useless-os:cli
docker push ghcr.io/OWNER/useless-os:0.1.0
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

Build the CLI image first, then:

```sh
bash image/iso/build.sh
```

That writes:

- `image/cache/useless-os-arm64.iso`
- `image/cache/useless-os-arm64.img`
- `image/cache/SHA256SUMS`

The ISO is a live ARM64 EFI image. The `.img` file is a persistent VM disk. Both keep Debian underneath, start the resident owner, start the agent console on tty1, and serve the web console on port 8787. A local build produced a 2.8G ISO marked bootable and an 8.0G disk with GRUB EFI. Booting that ISO in a VM is still a separate check.

## 4. Release tags

Push a version tag to build and publish automatically:

```sh
git tag v0.1.0
git push origin v0.1.0
```

`.github/workflows/release.yml` then:

1. Generates `CHANGELOG.md` from the commits since the previous tag
2. Downloads the pinned GGUF and checks its SHA-256
3. Builds the CLI image, the ISO, and the VM disk
4. Creates a GitHub release with the changelog and the image parts

GitHub release files must stay under 2 GiB, so the workflow gzips the images and splits them into parts. Reassemble with:

```sh
cat useless-os-arm64.iso.gz.part-* > useless-os-arm64.iso.gz
gunzip useless-os-arm64.iso.gz
```

`workflow_dispatch` builds the same artifacts without creating a release.

## 5. License and secrets

Licensing is deferred. Do not put API keys, owner keys, or `bundle.sig` from a development home into a published image. The Docker entrypoint creates a fresh owner key on first start.
