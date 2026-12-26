# Run Useless OS in Docker

[Useless OS](../README.md) · [Docs](INDEX.md) · [Choose a profile](../profiles/README.md) · [Image builds](IMAGE.md) · [Test the appliance](TEST.md#2-docker-appliance-checks)

**Choose what runs on the device.** [Core](#build-core) runs actions without a model download. [Local](#build) includes Qwen. For a restricted test, build [bench](#profiles) and [enroll two callers](#enroll-bench-callers). For a second visit, [keep two volumes](#storage-and-cold-start).

For an agent-led setup, use the [setup helper](AGENT_SETUP.md#choose-the-computer). It builds Core at a reviewed commit, checks the image and starts a loopback container with a home and a trusted volume. The operator approves pairing locally.

For an image only, use the [source build](../skills/build-docker/SKILL.md), [GHCR pull](../skills/pull-core/SKILL.md) or [release archive](../skills/download-release/SKILL.md) client skill. See [how to request one](AGENT_SETUP.md#prepare-an-image). The published images are Core. Local and bench need a source build and a verified model.

For the experimental factory on main, [capacity](FEATURES.md) includes visible container quotas. Running Useless OS in a container does not configure a sandbox engine. Choose a [managed runtime](OPENSHELL.md#prepare-the-device) separately. Keep privileged daemon sockets out of workers.

## Build

For Local or bench, download the pinned Qwen3 4B model from the repository root. For Core, [skip this download](#build-core). The GGUF is outside Git. If you already have `image/cache/mind.gguf`, skip the download and verify the existing file.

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

### Build Core

[Dockerfile.core](../image/Dockerfile.core) uses development policy and the `none` driver. It omits the inference engine and weights. Run from the repository root.

```sh
docker build --platform linux/arm64 -f image/Dockerfile.core \
  --build-arg USELESS_REVISION="$(git rev-parse HEAD)" \
  -t useless-os:core -t useless-os:core-arm64 .
docker run --rm --platform linux/arm64 useless-os:core do disk.read
```

[Release ISO](../.github/workflows/release.yml) builds the same Core images for ARM64 and x86-64, checks `disk.read`, pushes them to GHCR and packs `useless-os-core-arm64.tar` and `useless-os-core-amd64.tar` with the bootable artifacts. Local images with Qwen stay a local build.

To try the web UI, use the [persistent example](#storage-and-cold-start) with `useless-os:core`, a new container name and two new volumes. Expect `Unavailable` for inference until the operator [configures Remote](LLM.md#configure-remote). Use the container name you chose in subsequent commands. Core rejects the bench build option.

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
> All three images listen on all container interfaces in web mode. Protected routes require authentication. Development can use `secret.ask auth` and `auth.enable`. The [bench policy](../profiles/bench/policy.json) omits those actions. Use the [local enrollment command](#enroll-bench-callers) on bench.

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

For a running container, [extract a local JSONL file or delegate read-only evaluation](EVAL_API.md#docker). Keep the evaluator token separate from operator and caller credentials.

The example publishes the host port on loopback. Inside the container, `USELESS_WEB_LISTEN=0.0.0.0:8787` still exposes the listener to its container network. A non-loopback listener can also advertise an HTTP beacon. Use an isolated network during testing.

1. Open [the local console](http://127.0.0.1:8787). The page, hello endpoint and agent card are public. An unauthenticated protected request should return 401.
2. In a local terminal, capture a new passphrase with the hidden prompt and enable authentication. There is no factory password. Bench operators should [use the separate example below](#enroll-bench-callers).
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

### Enroll bench callers

Start a separate restricted device on a different loopback port. Use fresh volume names. Wait for boot to finish before enrolling.

```sh
docker run -d --name useless-bench --platform linux/arm64 --memory 8g \
  -p 127.0.0.1:8788:8787 \
  -v useless-bench-home-01:/var/lib/useless \
  -v useless-bench-trusted-01:/usr/lib/useless/trusted \
  useless-os:bench web
docker logs useless-bench
```

`enroll` is a local command. It can create the first verifier without granting the model any new actions. On first use it needs a passphrase supplied locally. This example prompts inside the container and passes the value to the enrollment process without putting it on the command line.

```sh
docker exec -it useless-bench bash -c '
  read -r -s -p "Choose a caller passphrase: " USELESS_AUTH_PASSPHRASE || exit 1
  printf "\n"
  export USELESS_AUTH_PASSPHRASE
  exec useless --home /var/lib/useless enroll analyst reviewer
'
```

The terminal prints one `name:token` line per caller. Keep the two values private and separate. Use only the text after the colon with the [live client](../examples/bench/README.md#live-reference-client). Its URL for this device is `http://127.0.0.1:8788`. Check model readiness before sending a real task.

Reissuing `enroll analyst` rotates that token. To revoke the reviewer **after the isolation test**, run `docker exec useless-bench useless --home /var/lib/useless enroll --revoke reviewer`. Confirm the old credential is refused. Stop the device with `docker stop useless-bench`.

## Update the model in a running container

Stop new work and follow [the model update procedure](LLM.md#update-path) for the pinned directory and home above. A model-only change can use `llm-update`. When prompt, skills or policy change, use a full boot. Restart the owner and check the installed hashes and the next report. Changing a Docker tag leaves the contents of existing named volumes in place.
