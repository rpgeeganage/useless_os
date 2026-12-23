# Useless OS

Useless OS is an experimental agent-first appliance for a small device or a shop box.

You talk in ordinary language. The owning mind reads trusted skills and asks the body for typed actions. The body is the `useless` binary. Debian stays underneath. The console is a prompt. It is not an interactive shell.

```mermaid
flowchart LR
  User["You"] --> Surface["Console / web / intend"]
  Surface --> Owner["Resident owner"]
  Owner --> Mind["Local Qwen or stub"]
  Mind --> Gate["Policy + capacity gate"]
  Gate --> Body["Typed body actions"]
  Body --> Debian["Debian underneath"]
```

## What this cut can do

| Surface | What you get |
|---|---|
| CLI console | ASCII banner, bigger-LLM notice, capacity notice, device-connect ask |
| Web console | Same owner, Codex-style terminal, desktop viewer, world map |
| `intend` | One prompt to the resident owner, with history |
| `do` | Direct typed body action, used by host checks |

The owner is a sentinel. It patrols disk, memory, the model, guests, reminders, and calendar events. Boot ranks features as essential, good to have, or nice to have. If the machine is short on RAM, CPU, or disk, later ranks stay off and the console names the limited features.

## Start here

| If you want to | Read |
|---|---|
| Try it on this machine | [How to use Useless OS](docs/GUIDE.md) |
| Understand the whole cut | [How Useless OS works](docs/HOW_IT_WORKS.md) |
| See parts and boot order | [Architecture](docs/architecture.md) |
| Look up a command or action | [CLI](docs/CLI.md) |
| Run host or Docker checks | [Test](docs/TEST.md) |
| Build Docker, ISO, or Pi images | [Docker](docs/DOCKER.md) and [Image](docs/IMAGE.md) |
| See what is still missing | [Limits](docs/LIMITS.md) |

Reference pages: [Policy](docs/POLICY.md), [Trusted source](docs/TRUSTED_SOURCE.md), [LLM drivers](docs/LLM.md), [State](docs/STATE.md), [Development plan](docs/DEVELOPMENT_PLAN.md).

## Host development

Host tests use the stub driver. The stub echoes the prompt. It does not carry out the job. Use `do` for typed actions on the host.

```sh
cargo test
cargo run -- init
cargo run -- boot
cargo run -- do skill.list
cargo run -- do capacity.read
cargo run -- console
cargo run -- web
```

Open `http://127.0.0.1:8787` after `web` starts.

Ordinary-language jobs run on the Docker image, where the local Qwen mind is loaded.

## Docker appliance

```sh
docker build --platform linux/arm64 -f image/Dockerfile -t useless-os:cli .
docker run --rm -it --platform linux/arm64 --memory 8g useless-os:cli
```

Give the container at least 8 GiB if you want the full feature rank. A smaller memory limit still boots. The body then turns later feature ranks off and says so.

State lives in `var/` on the host and in `/var/lib/useless` in the image.

## License

This project is free to use for non-commercial purposes. Ruwan Geeganage retains all rights. See [LICENSE](LICENSE). Commercial use requires written permission.
