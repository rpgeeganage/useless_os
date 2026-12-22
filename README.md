# Useless OS

Useless OS is an experimental agent-first CLI operating appliance for a small device or a shop box.

The device exists to run one owning agent. The body owns storage, process control, policy, and the LLM driver. The mind asks the body to act. Prompt, policy, driver, and model load only from a trusted signed source.

This cut runs as a Debian ARM64 Docker image. It is CLI only. A graphical interface and a bootable kernel come later.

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
| [State](docs/STATE.md) | Every file under the device home |
| [Limits](docs/LIMITS.md) | What this cut does not do yet |

## Host development

Host tests use the stub driver and do not need the 2.5 GB model.

```sh
cargo test
cargo run -- init
cargo run -- boot
cargo run -- self-model
cargo run -- do mind.ask --text "status"
cargo run -- do file.write notes.txt --text "hello"
cargo run -- do file.read notes.txt
```

## Docker appliance

Download the GGUF, then build and run the Debian image. See [Docker](docs/DOCKER.md).

```sh
docker build --platform linux/arm64 -f image/Dockerfile -t useless-os:cli .
docker run --rm -it --platform linux/arm64 --memory 8g useless-os:cli
```

State lives in `var/` on the host and in `/var/lib/useless` in the image. The CLI is named `useless`.
