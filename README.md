# Useless OS

Useless OS is an experimental agent-first CLI operating appliance for a small device or a shop box.

The device exists to run one owning agent. The body owns storage, process control, policy, skills, and the LLM driver. The mind asks the body to act. A user can ask the mind to build more agents. Prompt, policy, skills, driver, and model load only from a trusted signed source.

Underneath, the machine stays a normal Debian OS. User requirements are handled in user land: the mind, skills, and typed body actions. The body does not give the user a shell.

This cut runs as a Debian Docker image and can build an ARM64 ISO, an x86_64 ISO, and a Raspberry Pi disk image. Talk to the resident owning mind from the CLI console or the web console. The console prints a banner, says if a bigger LLM is missing, and asks when a USB device is connected. The same consoles can browse a page, use the camera, show pictures, remember world facts, keep reminders, and do the other desktop jobs in the skill catalog. The owner patrols the device and prints a notice when something needs attention.

## Read this first

| Document | What it covers |
|---|---|
| [Development plan](docs/DEVELOPMENT_PLAN.md) | Current build contract and status |
| [How Useless OS works](docs/HOW_IT_WORKS.md) | Complete behavior of this cut |
| [Architecture](docs/architecture.md) | Parts, boot order, and design limits |
| [CLI](docs/CLI.md) | Every command, flag, action, and exit |
| [Policy](docs/POLICY.md) | Policy file, allow list, and path rules |
| [Trusted source](docs/TRUSTED_SOURCE.md) | Signing, hashes, and fail-closed boot |
| [LLM drivers](docs/LLM.md) | Manifest, drivers, and trusted model update |
| [Docker](docs/DOCKER.md) | Image build and run |
| [Test](docs/TEST.md) | Local host and Docker checks |
| [Image](docs/IMAGE.md) | Docker publish, bootable ISO, and release-tag builds |
| [State](docs/STATE.md) | Every file under the device home |
| [Limits](docs/LIMITS.md) | What this cut does not do yet |

## Host development

Host tests use the stub driver and do not need the 2.5 GB model. The stub echoes the user prompt. It does not carry out the job. Use `do` for typed body actions on the host.

```sh
cargo test
cargo run -- init
cargo run -- boot
cargo run -- self-model
cargo run -- do skill.list
cargo run -- do dir.list
cargo run -- intend "what can you do"
cargo run -- owner
cargo run -- console
cargo run -- web
```

Open `http://127.0.0.1:8787` after `web` starts.

Ordinary-language jobs run on the Docker image, where the local Qwen mind is loaded. The full local checklist is in [Test](docs/TEST.md). Publish steps are in [Image](docs/IMAGE.md).

## License

This project is free to use for non-commercial purposes. Ruwan Geeganage retains all rights. See [LICENSE](LICENSE). Commercial use requires written permission.

## Docker appliance

Download the GGUF, then build and run the Debian image. See [Docker](docs/DOCKER.md).

```sh
docker build --platform linux/arm64 -f image/Dockerfile -t useless-os:cli .
docker run --rm -it --platform linux/arm64 --memory 8g useless-os:cli
```

State lives in `var/` on the host and in `/var/lib/useless` in the image. The CLI is named `useless`.
