# Docker appliance

This cut is tested as a Debian 13 ARM64 container. The container is a normal Debian OS underneath. User land handles the user's requests. The default process is the CLI console. The same image can serve the web console on port 8787. Operator steps are in [How to use Useless OS](GUIDE.md). Local checks are in [Test](TEST.md). Publish steps are in [Image](IMAGE.md).

Give the container at least 8 GiB of memory for the full feature rank. A smaller `--memory` still boots. Boot then limits later ranks and prints the capacity notice.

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

Then build:

```sh
docker build --platform linux/arm64 -f image/Dockerfile -t useless-os:cli .
```

The Dockerfile checks the GGUF SHA-256 during the image build and pins `llama.cpp` to commit `e251ff1`.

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

`.dockerignore` excludes markdown except `trusted/prompt.md` and `trusted/skills/**/SKILL.md`.

## Run

```sh
docker run --rm -it --platform linux/arm64 --memory 8g useless-os:cli
```

The entrypoint initializes the device on first start, boots, starts the resident owner, and opens the console.

Web console:

```sh
docker run --rm --platform linux/arm64 --memory 8g -p 8787:8787 useless-os:cli web
```

Then open `http://127.0.0.1:8787`. The image listens on `0.0.0.0:8787`. That public listener requires caller authentication immediately. There is no factory passphrase. Unlock the running container from the host:

```sh
docker run -d --name useless-web --platform linux/arm64 --memory 8g -p 8787:8787 useless-os:cli web
printf 'choose-a-passphrase\n' | docker exec -i useless-web useless --home /var/lib/useless do secret.ask auth
docker exec useless-web useless --home /var/lib/useless do auth.enable
```

Then reload the page and enter that passphrase. See [Learn Useless OS](LEARN.md#2-initial-passphrases).

One-shot commands:

```sh
docker run --rm --platform linux/arm64 --memory 8g useless-os:cli llm-status
docker run --rm --platform linux/arm64 --memory 8g useless-os:cli intend "what can you do"
docker run --rm --platform linux/arm64 --memory 8g useless-os:cli intend "goto my home folder"
docker run --rm --platform linux/arm64 --memory 8g useless-os:cli intend "get me https://example.com"
docker run --rm --platform linux/arm64 --memory 8g useless-os:cli do pkg.search curl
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

The mind cannot perform this update through `do`.
