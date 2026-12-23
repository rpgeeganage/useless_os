<h1 align="center">
  <img src="docs/logo-banner.png" alt="Useless OS" width="720">
</h1>

<p align="center"><strong>The dog sleeps. The machine remembers.</strong></p>

<p align="center">
  <a href="#try-it-locally">Try it locally</a> ·
  <a href="#run-qwen-in-docker">Run Qwen in Docker</a> ·
  <a href="#connect-an-agent">Connect an agent</a> ·
  <a href="docs/INDEX.md">Documentation</a>
</p>

**Useless OS is an experimental Debian appliance that gives an AI agent its own computer.** Talk to the resident agent from a terminal or browser, send it a job from your editor, or let another agent call it over the network.

The agent can keep notes between boots, run a browser on the device, and give a guest agent a job. Each time it asks to do something, the `useless` runtime checks the caller's permissions, the signed policy, and the machine's capacity.

## Try it locally

Hide the dog treats. Boot the device again. See if it remembers.

From a fresh checkout on macOS or Linux with Cargo installed, run the following in the repository root. The host uses a stub that echoes prompts, so this example calls the memory actions directly with `do`. It needs no model download or API key.

```sh
cargo run --quiet -- init
cargo run --quiet -- boot
cargo run --quiet -- do memory.write treats --text "Top shelf, behind the oats."

cargo run --quiet -- boot
cargo run --quiet -- do memory.find oats
```

The write prints `remembered treats`. After the second boot, searching for `oats` finds the original `treats` note and its timestamp.

Run `init` only once. The host keeps its state in `var/`.

### Open the console

Run `cargo run -- web` and open [127.0.0.1:8787](http://127.0.0.1:8787). Start in **Talk**, check **Features** to see what this machine can run, or open **Agents** to connect another client.

> [!IMPORTANT]
> There is no factory passphrase. Localhost starts with authentication off. A public listener requires authentication immediately. Follow the [first passphrase guide](docs/LEARN.md#2-initial-passphrases) to set one with `secret.ask auth` and `auth.enable`. Keep passwords and API keys out of chat.

<details>
<summary>More things to try from the terminal</summary>

| Command | What it does |
| --- | --- |
| `cargo run -- do skill.list` | List the signed skills available to the agent |
| `cargo run -- do capacity.read` | See which features the device disabled at boot and why |
| `cargo run -- intend "What can you do?"` | Send one prompt to the resident agent |
| `cargo run -- console` | Start an interactive session. Type `quit` to leave |
| `cargo test` | Run the host test suite |

</details>

## Run Qwen in Docker

To give the agent jobs in plain language, run the ARM64 appliance. It loads **Qwen3 4B** locally through `llama.cpp`. An optional [external model](docs/LLM.md) can help when you configure a key.

Download the model once. The Docker build checks its SHA-256 hash.

```sh
mkdir -p image/cache
curl -fL -o image/cache/mind.gguf \
  https://huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF/resolve/main/Qwen3-4B-Instruct-2507-Q4_K_M.gguf

docker build --platform linux/arm64 -f image/Dockerfile -t useless-os:cli .
docker run --rm -it --platform linux/arm64 --memory 8g useless-os:cli
```

Try these prompts in the appliance console.

| Ask the agent | What to look for |
| --- | --- |
| “Remember that the treats are behind the oats.” | Ask where you put them a few turns later. |
| “Open `https://example.com`” | The device renders the page. The web console can stream its view. |
| “Build a guest agent that keeps notes.” | Ask which guests are running, then send the new guest a task. |

Give Docker at least 8 GiB of memory for the full feature set. Boot reports any limits caused by memory, CPU, or disk space. The example above discards container state on exit. To keep it, add `-v useless-state:/var/lib/useless` before the image name in `docker run`.

See the [Docker guide](docs/DOCKER.md) for the web console and the [image guide](docs/IMAGE.md) for ISO, VM, and Raspberry Pi builds.

## How a request runs

```mermaid
flowchart LR
  human["Console · Web · intend"] --> owner["Resident agent"]
  client["A2A · ACP"] --> owner
  owner -->|Requests an action| gate{"Allowed?"}
  direct["do · A2C"] --> gate
  gate -->|Yes| action["Run the action"]
  gate -->|No| refusal["Return the reason"]
  style owner fill:#ffe5bf,stroke:#f96e1b,color:#1b1411
  style gate fill:#1b1411,stroke:#85f99e,color:#85f99e
```

At boot, the runtime verifies the signed prompt, skills, policy, and model manifest. A skill tells the agent how to approach a job. The runtime decides whether to allow each action and records the outcome in the audit log.

Between requests, the resident agent checks disk space, memory, model health, guests, reminders, and calendar events. The web console's world map shows what it sees.

## Connect an agent

With the web console running, discover the device from a second terminal.

```sh
curl -fsS http://127.0.0.1:8787/.well-known/agent-card.json
```

| Interface | Use it to | Access |
| --- | --- | --- |
| **A2A** · `/a2a` | Give the resident agent a task | Guest actions except `script.run` |
| **ACP** · `/acp` or `useless acp` | Keep a session open from an editor | Same restrictions as A2A, including over stdio |
| **A2C** · `/a2c` | Request an action directly, bypassing the model | Reduced actions plus Wi-Fi and SMTP setup |
| **Operator** · console, web, `intend`, `do` | Work on the device locally or through the operator UI | Full owner policy |

A caller token can see only that caller's tasks and sessions. The operator token can see them all. `peer.login` stores a named caller token. A2A and ACP finish a turn before replying. Streaming and mid-turn cancellation are unavailable.

[Try the protocol examples](docs/LEARN.md#6-call-the-device-as-an-external-agent) · [Read the access policy](docs/POLICY.md)

## Know the limits

Debian provides the operating system. The console takes prompts. Remote callers have no interactive shell, MCP, or `script.run` access. Local guests have their own policy and cannot install packages, manage secrets, configure Wi-Fi, or control peers or Flipper devices.

The resident agent has no kernel isolation. Where policy permits it, `script.run` runs an unconfined user-land script. Treat the appliance as an experiment. Review the [current limits](docs/LIMITS.md) before giving it access to real devices or data.

Host tests use the stub. Local Qwen jobs, public SMTP delivery, a real Wi-Fi join, and Pi or x86 boot each need [separate checks](docs/TEST.md).

## Explore the project

| Start here | Go deeper |
| --- | --- |
| [First boot](docs/LEARN.md) · [Operator guide](docs/GUIDE.md) | [Commands and actions](docs/CLI.md) · [Skills](docs/SKILLS.md) |
| [How it works](docs/HOW_IT_WORKS.md) · [Architecture](docs/architecture.md) | [Trusted source](docs/TRUSTED_SOURCE.md) · [State](docs/STATE.md) |
| [Test guide](docs/TEST.md) · [Live checks](docs/TEST.md#4-live-smtp-real-wi-fi-join-and-iso-and-pi-boot) | [Development plan](docs/DEVELOPMENT_PLAN.md) · [All documentation](docs/INDEX.md) |

## License

Free for non-commercial use under the [license](LICENSE). Commercial use requires prior written permission from Ruwan Geeganage.
