<p align="center">
  <img src="docs/logo-banner.png" alt="Useless OS" width="720">
</p>

# Useless OS

Useless OS is an experimental agent-first appliance for a small device or a shop box.

You talk in ordinary language. The owning mind reads trusted skills and asks the body for typed actions. The body is the `useless` binary. Debian stays underneath. The console is a prompt. It is not an interactive shell.

```mermaid
flowchart LR
  User["You"] --> Surface["Console / web / intend / A2A / ACP"]
  Agent["External agent"] --> A2C["A2C typed body"]
  Surface --> Owner["Resident owner"]
  Owner --> Mind["Local Qwen or stub"]
  Mind --> Gate["Policy + capacity gate"]
  A2C --> Gate
  Gate --> Body["Typed body actions"]
  Body --> Debian["Debian underneath"]
```

## What this cut can do

| Surface | What you get |
|---|---|
| CLI console | ASCII banner, bigger-LLM notice, capacity notice, device-connect ask |
| Web console | Same owner, Talk-first tabs, desktop viewer, world map, Features board, and Agents channel |
| `intend` | One prompt to the resident owner, with history |
| `do` | Direct typed body action, used by host checks |
| A2A / ACP | External agents and editors talk to the same owning mind |
| A2C | A remote brain runs a reduced list of typed body actions, including Wi-Fi and SMTP setup. No shell |

First boot has **no factory passphrase**. On localhost, caller authentication stays off until you store a passphrase and run `auth.enable`. Docker, ISO, and Pi web listeners are public and require that passphrase immediately. See [Learn Useless OS](docs/LEARN.md).

The owner is a sentinel. It patrols disk, memory, the model, guests, reminders, and calendar events. Boot ranks features as essential, good to have, or nice to have. If the machine is short on RAM, CPU, or disk, later ranks stay off and the console names the limited features.

## Start here

| If you want to | Read |
|---|---|
| Learn the OS from a cold start | [Learn Useless OS](docs/LEARN.md) |
| Set the first caller, vault, Wi-Fi, or SMTP secret | [Learn Useless OS](docs/LEARN.md#2-initial-passphrases) |
| Try it on this machine | [How to use Useless OS](docs/GUIDE.md) |
| Understand the whole cut | [How Useless OS works](docs/HOW_IT_WORKS.md) |
| See parts and boot order | [Architecture](docs/architecture.md) |
| Look up a command or action | [CLI](docs/CLI.md) |
| See every signed skill | [Skills](docs/SKILLS.md) |
| Call the device as another agent | [Learn Useless OS](docs/LEARN.md#6-call-the-device-as-an-external-agent) |
| Run host or Docker checks | [Test](docs/TEST.md) |
| Prove live SMTP, a real Wi-Fi join, and ISO and Pi boot | [Test](docs/TEST.md#4-live-smtp-real-wi-fi-join-and-iso-and-pi-boot) |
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
