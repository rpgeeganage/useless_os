<h1 align="center">
  <img src="docs/logo-banner.png" alt="Useless OS" width="720">
</h1>

<p align="center"><strong>The dog sleeps. The machine remembers.</strong></p>

<p align="center">
  <a href="#investigate-a-failed-bench-test">Investigate a failed bench test</a> ·
  <a href="#try-the-development-host">Try the development host</a> ·
  <a href="#run-qwen-in-docker">Run Qwen in Docker</a> ·
  <a href="docs/INDEX.md">Documentation</a>
</p>

**Useless OS is an experimental Debian appliance that gives an AI agent its own computer.** The first useful job for this working tree is a bench investigation: an agent asks why a test failed and retrieves a report backed by the log.

The model proposes work. The `useless` runtime decides what can run. This working tree is not a supported release. The published tag `v0.0.3` is a different cut. See [Release readiness](docs/RELEASE_READINESS.md).

## Investigate a failed bench test

Start here when a hardware or software bench job failed and you want a report tied to the log, not a guessed cause.

The intended bench profile is restricted: read the staged log, write a new report, and say when evidence is missing. Archive, copy, move, download, browser, and removable-disk jobs stay disabled or unverified on that profile until they are checked. See [Limits](docs/LIMITS.md).

The disposable dry-run path is:

```sh
python3 examples/bench/client.py --dry-run
python3 scripts/bench_eval.py --dry-run
python3 scripts/bench_soak.py --dry-run
```

Those dry runs check files and planned requests. They do not launch a model, flash a board, or qualify a device soak. A stub echo is not a bench investigation. Reset a disposable home by stopping leftover owner processes and deleting that throwaway directory. Do not run `init` against a home you still need. The sample prompts are in [examples/bench/README.md](examples/bench/README.md).

A live Qwen investigation on a named device is UNRUN. The five-developer pilot guide is [Pilot](docs/PILOT.md).

## Bench and development profiles

| Profile | Purpose | Current tree |
|---|---|---|
| Bench | Investigate a failed test from evidence | `profiles/bench` is present. A signed bench image build is UNRUN |
| Development | Host stub, Docker appliance, ISO, and Pi experiments | Present. Broader signed policy |

Keep the two homes separate. A profile switch must never overwrite an existing home or silently re-sign it.

## Try the development host

Hide the dog treats. Boot the device again. See if it remembers.

From a fresh checkout on macOS or Linux with Cargo installed, run the following in the repository root. The host uses a stub that echoes prompts, so this example calls the memory actions directly with `do`. It needs no model download or API key.

```sh
cargo run --quiet --locked -- init
cargo run --quiet --locked -- boot
cargo run --quiet --locked -- do memory.write treats --text "Top shelf, behind the oats."

cargo run --quiet --locked -- boot
cargo run --quiet --locked -- do memory.find oats
```

The write prints `remembered treats`. After the second boot, searching for `oats` finds the original `treats` note and its timestamp.

Run `init` only once. The host keeps its state in `var/`. Prefer a throwaway `--home` when you do not want to touch `var/`.

### Open the console

Run `cargo run --locked -- web` and open [127.0.0.1:8787](http://127.0.0.1:8787). Start in **Talk**, check **Features** to see what this machine can run, or open **Agents** to connect another client.

> [!IMPORTANT]
> There is no factory passphrase. Localhost starts with authentication off. A public listener requires authentication immediately. Authentication stays required even behind a loopback TLS terminator. Follow the [first passphrase guide](docs/LEARN.md#2-initial-passphrases) to set one with `secret.ask auth` and `auth.enable`. Keep passwords and API keys out of chat.

<details>
<summary>More things to try from the terminal</summary>

| Command | What it does |
| --- | --- |
| `cargo run --locked -- do skill.list` | List the signed skills available to the agent |
| `cargo run --locked -- do capacity.read` | See which features the device disabled at boot and why |
| `cargo run --locked -- intend "What can you do?"` | Send one prompt to the resident agent |
| `cargo run --locked -- console` | Start an interactive session. Type `quit` to leave |
| `cargo test --locked --no-fail-fast` | Run the host test suite |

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

Give Docker at least 8 GiB of memory for the full feature set. Boot reports any limits caused by memory, CPU, or disk space. The example above discards container state on exit. To keep it, add `-v useless-state:/var/lib/useless` before the image name in `docker run`.

The current development image still listens on `0.0.0.0:8787`. Publish that port on host loopback if you need a private path: `-p 127.0.0.1:8787:8787`. See the [Docker guide](docs/DOCKER.md) for storage, cold start, authentication, and backup restore. See the [image guide](docs/IMAGE.md) for ISO, VM, and Raspberry Pi builds.

A current-tree Docker rebuild is UNRUN in this documentation pass.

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

## Connect an agent

With the web console running, discover the device from a second terminal.

```sh
curl -fsS http://127.0.0.1:8787/.well-known/agent-card.json
```

| Interface | Use it to | Access |
| --- | --- | --- |
| **A2A** · `/a2a` | Give the resident agent a task | Guest actions except `script.run` |
| **ACP** · `/acp` or `useless acp` | Keep a session open from an editor | Same restrictions as A2A, including over stdio |
| **A2C** · `/a2c` | Request an action directly, bypassing the model | Reduced actions plus Wi-Fi and SMTP setup on the development profile |
| **Operator** · console, web, `intend`, `do` | Work on the device locally or through the operator UI | Full owner policy |

A caller token can see only that caller's tasks and sessions. The operator token can see them all. Named setup actions need an explicit operator grant.

[Try the protocol examples](docs/LEARN.md#6-call-the-device-as-an-external-agent) · [Read the access policy](docs/POLICY.md)

## Know the limits

Debian provides the operating system. The console takes prompts. Remote callers have no interactive shell, MCP, or `script.run` access. Treat the appliance as an experiment. Review the [current limits](docs/LIMITS.md) before giving it access to real devices or data.

Host tests use the stub. Local Qwen jobs, public SMTP delivery, a real Wi-Fi join, Pi or x86 boot, hosted CI, and a seven-day device soak each need [separate checks](docs/TEST.md).

## Verification

| Date | Revision | Device | Method | Result |
|---|---|---|---|---|
| 2026-12-23 | `5a4aa15` dirty working tree | this Mac | `cargo test --locked --no-fail-fast` | PASS. 82 unit, 99 runtime, 29 web |
| 2026-12-23 | `5a4aa15` dirty working tree | this Mac | `cargo fmt --all -- --check` | PASS |
| 2026-12-23 | `5a4aa15` dirty working tree | this Mac | `cargo clippy --locked --all-targets -- -D warnings` | PASS |
| 2026-12-23 | `5a4aa15` dirty working tree | this Mac | soak, eval, and client dry runs | PASS for dry-run only. Not a live model or device result |
| 2026-12-23 | `5a4aa15` dirty working tree | this Mac | `python3 -m unittest discover -s tests -p 'test_bench*.py'` | PASS. 35 tests |
| 2026-12-23 | `5a4aa15` dirty working tree | hosted CI | `.github/workflows/check.yml` | UNRUN |
| 2026-12-23 | `5a4aa15` dirty working tree | Qwen appliance | live bench investigation | UNRUN |
| 2026-12-23 | `5a4aa15` dirty working tree | Pi / x86 ISO | boot | UNRUN |

## Explore the project

| Start here | Go deeper |
| --- | --- |
| [First boot](docs/LEARN.md) · [Operator guide](docs/GUIDE.md) | [Commands and actions](docs/CLI.md) · [Skills](docs/SKILLS.md) |
| [How it works](docs/HOW_IT_WORKS.md) · [Architecture](docs/architecture.md) | [Trusted source](docs/TRUSTED_SOURCE.md) · [State](docs/STATE.md) |
| [Test guide](docs/TEST.md) · [Pilot](docs/PILOT.md) | [Release readiness](docs/RELEASE_READINESS.md) · [All documentation](docs/INDEX.md) |

## License

Free for non-commercial use under the [license](LICENSE). Commercial use requires prior written permission from Ruwan Geeganage.
