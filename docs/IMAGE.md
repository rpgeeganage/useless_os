# Publish Useless OS as an image

This cut ships as a Debian 13 ARM64 Docker image. That image is the current OS appliance. It is a normal Debian userspace with the owning agent in the terminal. It is not a bootable kernel, ISO, or VM disk.

A later bootable image can keep the same contract: Debian underneath, user land for every user request, signed prompt and skills, local Qwen as the main mind.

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

## 3. What a proper OS image still needs

A bootable ISO or VM disk is not implemented. Publishing one later should keep Debian as the OS underneath and start the same `useless` console.

That later image would need:

1. A Debian ARM64 or x86_64 root filesystem with `useless`, `llama-cli`, the signed trusted source, and the GGUF.
2. A bootloader and kernel. This cut does not replace Linux.
3. First boot that runs the same `init` and `boot` path as the Docker entrypoint, then opens the agent console on the terminal.
4. Persistent state for `/var/lib/useless`.
5. The same policy: no user shell, typed body actions, Debian package installs from the configured archive.
6. A published checksum for the ISO or disk image, matching the model pin already used by Docker.

Until that image exists, treat Docker as the installable OS appliance. Do not describe the current tree as a bootable ISO.

## 4. License and secrets

Licensing is deferred. Do not put API keys, owner keys, or `bundle.sig` from a development home into a published image. The Docker entrypoint creates a fresh owner key on first start.
