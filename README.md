<p align="center">
  <img src="docs/logo-banner.png" alt="Useless OS" width="720">
</p>

# Useless OS

**The device that answers.**

Useless OS is an experimental agent-first appliance. You talk in ordinary language. A resident owning mind reads signed skills and asks the body for typed actions. The body is the `useless` binary. Debian stays underneath. The console is a prompt. It is not a shell.

Humans are welcome. They are second. The first-class user is the owning agent, then any other agent that knocks on a named door.

```mermaid
flowchart LR
  Person["Person"] --> Prompt["Console / web / intend"]
  Editor["Editor or agent"] --> MindDoor["A2A / ACP"]
  Brain["Remote brain"] --> BodyDoor["A2C typed body"]
  Prompt --> Owner["Resident owner"]
  MindDoor --> Owner
  Owner --> Mind["Local Qwen, or stub on the host"]
  Mind --> Gate["Policy + capacity gate"]
  BodyDoor --> Gate
  Gate --> Body["Typed body actions"]
  Body --> Debian["Debian underneath"]
```

## Why this exists

Most machines still treat the agent as a guest in a human operating system. Useless OS flips that. The device exists to run one owning mind. Prompt, policy, skills, driver, and model enter only from a signed trusted source. The mind never receives a shell, a vault key, or a secret value. Language is not authority.

The local Qwen3 4B mind is the main mind. A frontier model is extra help after a key is stored. It does not replace the local mind.

## What you can do with this cut

| Surface | Who it is for | What happens |
|---|---|---|
| CLI console | Operator | Each line is a prompt to the owner |
| Web console | Operator | Talk-first tabs, device browse stream, world map, Features, Agents |
| `intend` | Operator or host check | One owner turn, with history |
| `do` | Host check | One typed body action |
| A2A | Another agent | Ask the owning mind. Reduced mind rights |
| ACP | An editor or client | One session with the owning mind. Reduced mind rights |
| A2C | A remote brain | Typed body actions from a reduced list. No mind, no shell |

First boot has **no factory passphrase**. On localhost, caller authentication stays off until you store a passphrase and run `auth.enable`. Docker, ISO, and Pi web listeners are public and require that passphrase immediately.

The owner is a sentinel. It patrols disk, memory, the model, guests, reminders, and calendar events. Boot ranks features as essential, good to have, or nice to have. If the machine is short on RAM, CPU, or disk, later ranks stay off and the console names the limited features.

## Rights in one page

| Caller | Mind | Body |
|---|---|---|
| Local console, web, `intend`, `do` | Full owner policy | Full owner policy |
| A2A or ACP | Guest subset, minus `script.run` | Same reduced list. No Wi-Fi join, package install, secrets, or `script.run` |
| A2C | None | Guest subset, minus `script.run`, plus Wi-Fi and SMTP config |
| Guest agent | Guest policy | Guest policy. No packages, secrets, Wi-Fi, peers, or Flipper |

A2A tasks and ACP sessions belong to the caller that created them. The operator token can see every task. A caller token sees only its own. `peer.login` stores a named caller token, not the operator web token.

This cut finishes an A2A or ACP turn before it replies. `CancelTask` therefore refuses a finished task. Streaming stays off.

## Start on this machine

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

## Documentation

Start with the page that matches the job.

| If you want to | Read |
|---|---|
| Read the whole documentation set | [Documentation](docs/INDEX.md) |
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

## What this cut will not do

It will not replace the kernel or Debian. It will not grow a GNOME desktop or an interactive user shell. It will not boot on a Flipper Zero. It will not give a remote caller `script.run`, a remote shell, MCP, or owner rights.

Live public SMTP, a real Wi-Fi join, Qwen ordinary-language jobs on the current image, and Pi or x86 boot remain separate checks. See [Limits](docs/LIMITS.md).

## License

This project is free to use for non-commercial purposes. Ruwan Geeganage retains all rights. See [LICENSE](LICENSE). Commercial use requires written permission.
