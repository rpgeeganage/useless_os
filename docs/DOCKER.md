# Run Qwen in Docker

[Useless OS](../README.md) · [Docs](INDEX.md) · [Choose a profile](../profiles/README.md) · [Image builds](IMAGE.md) · [Test the appliance](TEST.md#2-docker-appliance-checks)

**Want one conversation?** Build the development image and [run a disposable console](#run). **Want the machine to remember tomorrow?** [Keep two volumes](#storage-and-cold-start), then enroll locally.

## Build

From the repository root, download the pinned Qwen3 4B model. The GGUF is outside Git. If you already have `image/cache/mind.gguf`, skip the download and verify the existing file.

```sh
mkdir -p image/cache
curl -L --fail -o image/cache/mind.gguf \
  https://huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF/resolve/main/Qwen3-4B-Instruct-2507-Q4_K_M.gguf
```

Compare the file with the pin in the [Dockerfile](../image/Dockerfile). Stop if the check fails.

```sh
echo '3605803b982cb64aead44f6c1b2ae36e3acdb41d8e46c8a94c6533bc4c67e597  image/cache/mind.gguf' | shasum -a 256 -c -
```

Build the development image. The examples target ARM64. For x86-64, substitute `linux/amd64` in both build and run commands.

```sh
docker build --platform linux/arm64 -f image/Dockerfile \
  --build-arg USELESS_REVISION="$(git rev-parse HEAD)" \
  -t useless-os:cli .
```

The Debian 13 image checks the model digest again and builds `llama-cli` and `llama-server` from `llama.cpp` revision `e251ff1`. It includes Chromium, Python, Node.js, speech tools and NetworkManager. The service runs as `useless`. A tool being installed tells you little about host devices, network access or package privileges.

The Core image uses [Dockerfile.core](../image/Dockerfile.core). It has no engine and no weights. Direct actions work. Reasoning stays unavailable until a permitted remote provider is configured.

```sh
docker build --platform linux/arm64 -f image/Dockerfile.core \
  --build-arg USELESS_REVISION="$(git rev-parse HEAD)" \
  -t useless-os:core .
```

## Profiles

Development is the default. To select the restricted bench inputs during a separate build, use another tag.

```sh
docker build --platform linux/arm64 -f image/Dockerfile \
  --build-arg USELESS_PROFILE=bench \
  --build-arg USELESS_REVISION="$(git rev-parse HEAD)" \
  -t useless-os:bench .
```

[Profile selection](../image/select-profile.sh) precedes first-boot signing. Use a fresh home and trusted directory for each profile. See [the input matrix](../profiles/README.md) for the differences.

> [!WARNING]
> Both images configure web mode to listen on all container interfaces. That requires authentication. The [bench policy](../profiles/bench/policy.json) omits the actions for setting a passphrase and issuing tokens. Use local `enroll` on a bench home. The web enrollment steps below apply to **development**.

## Run

Give the container 8 GiB for the full memory rank and check its capacity notice. Model load and context size also affect memory use.

```sh
docker run --rm -it --platform linux/arm64 --memory 8g useless-os:cli
```

The console opens by default. Each run above starts a new device and discards its state on exit. For a single command, append `llm-status`, `do health.read` or `intend "what can you do"` after the tag.

## Storage and cold start

First boot writes to **two** locations. If you only persist the home, replacing the container can strand the key without its signed inputs.

| Mount | Keep it because… |
| --- | --- |
| `/var/lib/useless` | The home contains `owner.key`, configuration, vault, histories, caller state, workspaces and saved generations. |
| `/usr/lib/useless/trusted` | The selected prompt, model, policy and skills live here. `init` adds `bundle.sig` beside them. |

For a new development device, use two unused volume names. A new empty named volume takes its initial contents from the image. An existing volume can hide changed image contents. Leave room for the model in the trusted directory, installed vault, staging area and saved copies.

```sh
docker run -d --name useless-web --platform linux/arm64 --memory 8g \
  -p 127.0.0.1:8787:8787 \
  -v useless-dev-home-01:/var/lib/useless \
  -v useless-dev-trusted-01:/usr/lib/useless/trusted \
  useless-os:cli web
docker logs useless-web
```

The [entrypoint](../image/entrypoint.sh) initializes only when `config.json` is missing. It boots, launches the owner and polls for `owner.port` for up to about ten seconds before starting the requested command. Model loading can take longer.

```sh
docker exec useless-web useless --home /var/lib/useless llm-status
docker exec useless-web cat /var/lib/useless/mind/model.state
docker exec useless-web tail -n 30 /tmp/useless-owner.log
```

If the state file has yet to appear, check the boot log and wait for owner startup. Measure **cold start** from container start until [model readiness](LLM.md#readiness). Record the next job's elapsed time separately.

## Private bind, authentication, and recovery

The example publishes the host port on loopback. Inside the container, `USELESS_WEB_LISTEN=0.0.0.0:8787` still exposes the listener to its container network. A non-loopback listener can also advertise an HTTP beacon. Use an isolated network during testing.

1. Open [the local console](http://127.0.0.1:8787). The page, hello endpoint and agent card are public. An unauthenticated protected request should return 401.
2. In a local terminal, capture a new passphrase with the hidden prompt and enable authentication. There is no factory password. On bench, use `useless --home /var/lib/useless enroll CALLER` instead of `auth.enable` and `caller.add`.
3. Reload the page, log in, then check `model_state` in the operator's `/api/status` response. For a protocol client, [issue a named token](LEARN.md#2-initial-passphrases).

```sh
docker exec -it useless-web useless --home /var/lib/useless do secret.ask auth
docker exec useless-web useless --home /var/lib/useless do auth.enable
docker exec useless-web useless --home /var/lib/useless do auth.status
```

For a reverse proxy, verify unauthenticated requests are still refused through the proxy. A development server listening directly on loopback can allow local requests until you enable authentication. Keep credentials out of images, logs and command arguments.

Stop and resume this same device with the following commands.

```sh
docker stop useless-web
docker start useless-web
```

Before replacing it, stop writers and [back up both directories](STATE.md#backup-and-restore) with the matching image digest. Restore onto a fresh pair of volumes at the same paths. Check the active generation, authentication and a known file before reconnecting clients. Investigate unexpected recovery or missing credentials before proceeding.

## Update the model in a running container

Stop new work and follow [the model update procedure](LLM.md#update-path) for the pinned directory and home above. A model-only change can use `llm-update`. When prompt, skills or policy change, use a full boot. Restart the owner and check the installed hashes and the next report. Changing a Docker tag leaves the contents of existing named volumes in place.
