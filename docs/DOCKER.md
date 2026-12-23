# Docker appliance

This cut is a Debian 13 ARM64 container. The container is a normal Debian OS underneath. User land handles the user's requests. The default process is the CLI console. The same image can serve the web console on port 8787. Operator steps are in [How to use Useless OS](GUIDE.md). Local checks are in [Test](TEST.md). Publish steps are in [Image](IMAGE.md).

Give the container at least 8 GiB of memory for the full feature rank. A smaller `--memory` still boots. Boot then limits later ranks and prints the capacity notice.

## Profiles

The default build is the development image. It keeps `trusted/` and `image/policy.json`.

A bench image is an explicit build option:

```sh
docker build --platform linux/arm64 -f image/Dockerfile \
  --build-arg USELESS_PROFILE=bench \
  --build-arg USELESS_REVISION="$(git rev-parse HEAD)" \
  -t useless-os:bench .
```

That option runs `image/select-profile.sh` after the development trusted files are copied and before first-boot signing. If `profiles/bench/policy.json` and `profiles/bench/prompt.md` exist, they replace the development policy and prompt. If those files are missing, the bench build fails closed.

`profiles/bench` is in this tree. A development image is still the default. A bench image build for this tree is UNRUN. Do not treat a development image as a bench image.

A profile switch must never overwrite a user's existing home or silently re-sign it. The entrypoint runs `init` only when `$USELESS_HOME/config.json` is absent. An existing volume keeps its owner key, vault, and signature.

## Build

The GGUF is not stored in git. Download it once into the build cache:

```sh
mkdir -p image/cache
curl -L --fail -o image/cache/mind.gguf \
  https://huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF/resolve/main/Qwen3-4B-Instruct-2507-Q4_K_M.gguf
shasum -a 256 image/cache/mind.gguf
```

The expected SHA-256 is:

```text
3605803b982cb64aead44f6c1b2ae36e3acdb41d8e46c8a94c6533bc4c67e597
```

Then build the development image:

```sh
docker build --platform linux/arm64 -f image/Dockerfile -t useless-os:cli .
```

The Dockerfile checks the GGUF SHA-256 during the image build and pins `llama.cpp` to commit `e251ff1`. It labels the image with revision, architecture, model, profile, and source manifest digest when those build args are supplied. Missing GGUF or a hash mismatch fails the build. The build does not fall back to another tag.

The image contains:

- Debian 13, including the normal `apt` package manager
- `useless`
- `llama-cli`
- `llama-server`
- `espeak-ng` for speech playback
- `python3`, `nodejs`, and NetworkManager for user-land code and Wi-Fi
- `trusted/prompt.md`, trusted Agent Skills, image policy, image `llm.json`
- `models/mind.gguf` for Qwen3-4B-Instruct-2507 Q4_K_M

The Docker image installs NetworkManager. Live Wi-Fi join still needs a real wireless device inside the container.

The container process runs as `useless`. First start writes `bundle.sig` into `/usr/lib/useless/trusted`, so that directory is owned by `useless`. Keep the owner key in the home volume. Do not publish that key or the signature from a development home.

`.dockerignore` excludes `docs`, `tests`, `tmp`, credentials, and cached ISO or disk images. It keeps signing inputs: `trusted/prompt.md`, `trusted/skills/**/SKILL.md`, `image/policy.json`, `image/llm.json`, and `image/cache/mind.gguf`. Profile markdown under `profiles/` is kept so a later bench prompt can enter the build context.

## Storage and cold start

Keep device state on a named volume. Do not reuse a development home for a bench profile, and do not point a new profile at an existing home.

```sh
docker volume create useless-state
docker run --rm -it --platform linux/arm64 --memory 8g \
  -v useless-state:/var/lib/useless \
  useless-os:cli
```

The first start creates the owner key, signs the trusted inputs, and copies them into the vault. Later starts reuse that home. The first model hash can take several minutes. One-shot `docker run --rm` without a volume starts from an empty home every time.

Cold start is the time from container start until the resident owner reports the model ready. Record that separately from a warm job. A host stub run does not measure appliance cold start.

## Run

```sh
docker run --rm -it --platform linux/arm64 --memory 8g useless-os:cli
```

The entrypoint initializes the device on first start, boots, starts the resident owner, and opens the console.

## Private bind, authentication, and recovery

The intended bench default is a private bind on loopback. Authentication stays required even when a TLS terminator on the same host forwards to that loopback listener. There is no factory secret. Enrollment stays local.

The current development image still sets `USELESS_WEB_LISTEN=0.0.0.0:8787`. That public listener requires caller authentication immediately. This page does not change host networking.

To keep the published port on the host loopback while the current image still listens on all container interfaces:

```sh
docker run -d --name useless-web --platform linux/arm64 --memory 8g \
  -p 127.0.0.1:8787:8787 \
  -v useless-state:/var/lib/useless \
  useless-os:cli web
```

Then open `http://127.0.0.1:8787`. Unlock the running container from the host:

```sh
printf 'choose-a-passphrase\n' | docker exec -i useless-web useless --home /var/lib/useless do secret.ask auth
docker exec useless-web useless --home /var/lib/useless do auth.enable
```

Then reload the page and enter that passphrase. See [Learn Useless OS](LEARN.md#2-initial-passphrases). Do not put the passphrase, certificate key, or owner key in the image or the repository.

If a loopback TLS terminator is placed in front of the listener, keep requiring the caller passphrase or caller token on the forwarded requests. Loopback TLS is not a substitute for authentication.

Advertise only a configured authenticated HTTPS endpoint off the device. When that endpoint is absent, leave discovery unused. The current public listener still advertises an HTTP LAN beacon; that is development behavior, not a bench claim.

Restore a backup onto a fresh device:

1. Keep the last known good image tag and the matching state backup.
2. Start a new volume or a new unused home. Do not reuse a half-written home.
3. Copy the backup into that fresh home.
4. Boot the last known good image against that home.
5. Confirm `auth.status` and the vault before serving callers.
6. Never reset credentials silently. If the backup lacks the caller passphrase hash, stop and enroll locally.

One-shot commands:

```sh
docker run --rm --platform linux/arm64 --memory 8g useless-os:cli llm-status
docker run --rm --platform linux/arm64 --memory 8g useless-os:cli intend "what can you do"
docker run --rm --platform linux/arm64 --memory 8g useless-os:cli do health.read
```

Each `docker run --rm` starts with an empty home, so the entrypoint runs `init` and `boot` again.

## Update the model in a running container

The trusted directory inside the image is `/usr/lib/useless/trusted`.

1. Replace `models/mind.gguf` or `llm.json`.
2. Keep `llm.json` `sha256` equal to the new file hash.
3. Run `useless --home /var/lib/useless sign`.
4. Run `useless --home /var/lib/useless llm-update`.

If prompt, policy, or skills also changed, run `boot` instead of `llm-update`.

The mind cannot perform this update through `do`. Image builds for this cut were not rerun in this documentation pass.
