# Useless OS documentation

This is the documentation set for the current working tree. If a behavior is not in [How Useless OS works](HOW_IT_WORKS.md), this tree does not implement it. The published tag `v0.0.3` is a different cut. Start with a bench failure investigation in the [README](../README.md). The bench profile lives in `profiles/bench`. A signed bench image and a live investigation are UNRUN.

<p align="center">
  <img src="logo.png" alt="Useless OS mark" width="96">
</p>

## Bench and development

The first job is an agent asking a bench why a test failed and retrieving a report backed by the log. The bench profile is restricted. The development profile keeps the broader signed policy. Keep those homes separate.

## Read this first

| Page | Use it when |
|---|---|
| [Learn Useless OS](LEARN.md) | You are starting from a cold machine, setting the first secrets, or calling the device as another agent |
| [How to use Useless OS](GUIDE.md) | You want operator steps on the host, Docker, ISO, or Pi |
| [How Useless OS works](HOW_IT_WORKS.md) | You need the full behavior contract |
| [Architecture](architecture.md) | You need parts, boot order, and the gate |
| [CLI](CLI.md) | You need a command, flag, or typed action |
| [Skills](SKILLS.md) | You need the signed Agent Skills catalog |
| [Test](TEST.md) | You need host, Docker, or live checks |
| [Limits](LIMITS.md) | You need what is implemented and what is still out |
| [Policy](POLICY.md) | You need the signed allow list and guest or remote subsets |
| [Trusted source](TRUSTED_SOURCE.md) | You need how prompt, policy, skills, and model enter the vault |
| [LLM drivers](LLM.md) | You need stub, llama.cpp, and frontier enhancement |
| [State](STATE.md) | You need files under the home directory |
| [Docker](DOCKER.md) | You need the Debian appliance image |
| [Image](IMAGE.md) | You need ISO, VM disk, or Pi image builds |
| [Development plan](DEVELOPMENT_PLAN.md) | You need the working contract, recorded outcomes, and the next step |
| [Pilot](PILOT.md) | You are preparing a one-bench developer trial |
| [Release readiness](RELEASE_READINESS.md) | You need the HOLD decision and missing evidence |

The repository start page is [README](../README.md).

## The product in one page

Useless OS is an agent-first appliance. Debian stays underneath. The `useless` binary is the body. One resident owning mind answers. People talk to that mind. Other agents call named doors.

| Name | Meaning |
|---|---|
| Body | The `useless` binary, vault, gate, guests, and audit log |
| Mind | The resident owner. Console, web, `intend`, A2A, and ACP attach here |
| Model | Local Qwen3 4B on the appliance. Stub on host tests. Frontier is extra help |
| Skill | Advice in `SKILL.md`. Policy still decides |
| Action | A typed body job such as `file.read` or `wifi.join` |
| Guest | A named agent the owner can build, tell, and kill |
| Caller | An external agent with its own token |

The body does not parse the user sentence. The console does not become a shell. `script.run` is an owner typed action that starts `/bin/sh` in user land.

## How a turn works

1. A surface sends a prompt to the resident owner.
2. The owner waits for the local model if it is still loading.
3. The mind sees a trimmed history, the skill catalog, and the allow list for that caller.
4. The mind answers, or asks for a typed action.
5. The gate checks boot, remote rights, policy, and capacity.
6. The body runs the handler and writes an audit line.
7. The mind continues until it replies.

One turn runs at a time. An owner turn can wait up to 900 seconds, including the first model start.

## Surfaces

| Surface | Auth | Rights |
|---|---|---|
| CLI console | Caller passphrase after `auth.enable` | Owner |
| Web Talk / `/api/turn` | Cookie or operator token after auth | Owner |
| `intend` and `do` | Local process | Owner |
| Stdio `useless acp` | Local process | Remote mind list |
| HTTP A2A and ACP | Caller token or operator token after auth | Remote mind list |
| A2C | Same web auth | Reduced body list, including Wi-Fi and SMTP config |

Stdio ACP is a local command. It still uses the remote mind list, because ACP is an editor door, not the operator console.

## Rights contract

Local operator surfaces keep owner rights.

A remote A2A or ACP caller may ask the owning mind. That mind may request only the guest action subset, minus `script.run`, and only if owner policy also allows the action. The remote mind cannot install packages, join Wi-Fi, store secrets, run `script.run`, or take other owner jobs.

A remote A2C caller talks to the body. The list starts from the guest subset, drops `script.run`, and adds `wifi.list`, `wifi.join`, `wifi.status`, `mail.setup`, `mail.status`, `secret.store`, and `secret.status`. `secret.store` never returns the value. Chat uses `secret.ask`.

A2A tasks and ACP sessions are bound to the creating caller. The operator token, or a listener with authentication off, can see every task and session. A caller token sees only its own. An older task or session with no caller is hidden from remote callers.

`peer.login` posts the peer passphrase with a caller name derived from this device hostname, such as `peer-studio`. The stored token is that caller token.

This cut finishes the owner turn before A2A or ACP replies. `CancelTask` refuses a finished task. ACP `session/cancel` requires a real session. If the owner is busy, cancel is refused because the turn already has to finish. Streaming is off.

## First secrets

This cut ships with no factory passphrase.

| Secret | How the first value is set |
|---|---|
| Caller passphrase | `secret.ask auth`, then `auth.enable` |
| Caller token | `caller.add NAME`, or login with `caller` |
| Vault passphrase | `secret.ask vault`, then `crypt.enable` |
| Wi-Fi passphrase | Chat `secret.ask wifi`, or A2C `secret.store` |
| SMTP password | Chat `secret.ask smtp`, or A2C `secret.store` |

Do not paste a passphrase, password, or API key into the chat.

## What to run

Host stub:

```sh
cargo test
cargo run -- init
cargo run -- boot
cargo run -- console
```

Docker appliance with the local Qwen mind:

```sh
docker build --platform linux/arm64 -f image/Dockerfile -t useless-os:cli .
docker run --rm -it --platform linux/arm64 --memory 8g useless-os:cli
```

Live SMTP, a real Wi-Fi join, and ISO or Pi boot are in [Test](TEST.md#4-live-smtp-real-wi-fi-join-and-iso-and-pi-boot). Host stubs do not prove those checks.

## Intentionally left out

- Kernel or Debian replacement
- GNOME or a window manager
- An interactive user shell
- Booting Useless OS on a Flipper Zero
- A second local-model copy for guests
- MCP, a remote shell, or remote `script.run`

The current missing live checks and remaining experiment limits are in [Limits](LIMITS.md).
