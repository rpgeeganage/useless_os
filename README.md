<h1 align="center">
  <img src="docs/logo-banner.png" alt="Useless OS" width="720">
</h1>

<p align="center"><strong>The dog sleeps. The machine remembers.</strong></p>

<p align="center">
  <a href="#investigate-a-failed-bench-test">Try the bench case</a> ·
  <a href="#try-the-development-host">Boot locally</a> ·
  <a href="#boot-without-a-model">Try Core</a> ·
  <a href="#run-qwen-in-docker">Run Qwen</a> ·
  <a href="docs/INDEX.md">Docs</a> ·
  <a href="docs/RELEASE_READINESS.md">Release status</a>
</p>

**Useless OS gives an AI agent its own Debian computer.** Ask it why a test failed. It can read the log, write a report, and leave a file for the next shift to check. The local runtime decides which actions the agent can take.

> **Experimental · `v0.1.0` branch.** The [release decision](docs/RELEASE_READINESS.md) is **HOLD**. The [`v0.0.3` tag](https://github.com/rpgeeganage/useless_os/tree/v0.0.3) describes an earlier build.

## Investigate a failed bench test

The camera dropped out. Seven minutes into the run, the bench stopped. Would you replace the camera?

```text
02:10 start
02:11 temperature OK
02:12 camera disconnected
02:13 camera restored
02:14 calibration PASS
02:16 disk full while saving
02:17 abort
```

The camera recovered. **The disk filled while saving** and the log shows no recovery before the abort. Compare [run 27](examples/bench/run-27.log) with [run 28](examples/bench/missing-28.log), where the honest answer is **unknown**.

From the repository root, preview how a client would stage the log and read back the report. Then check the 100 evaluation cases. Both commands run offline with Python 3.12.

```sh
python3 examples/bench/client.py --dry-run
python3 scripts/bench_eval.py --dry-run
```

These commands check the fixtures and print a request plan. The [reference report](examples/bench/expected/report-27.txt) is the answer key. For a live run, choose a [permitted model](docs/LLM.md#modes), start in a fresh workspace and retrieve the actual report. [Walk through the case →](examples/bench/README.md)

## Try the development host

Hide the dog treats. Boot again. See if the machine remembers.

On macOS or Linux with Cargo installed, use a disposable copy of the signing inputs. Keep this terminal open for the rest of the example.

```sh
cargo build --locked
DEMO=$(mktemp -d)
cp -R trusted "$DEMO/trusted"
target/debug/useless --home "$DEMO/home" --trusted "$DEMO/trusted" init
target/debug/useless --home "$DEMO/home" boot
target/debug/useless --home "$DEMO/home" do memory.write treats --text "Top shelf, behind the oats."
target/debug/useless --home "$DEMO/home" boot
target/debug/useless --home "$DEMO/home" do memory.find oats
```

The write prints `remembered treats`. The search finds it by the word `oats` after a second boot. The host uses a stub that echoes prompts. Here `do` calls the memory actions directly, so you can try real storage without downloading a model.

### Open the console

```sh
target/debug/useless --home "$DEMO/home" web --listen 127.0.0.1:8787
```

Open [the console](http://127.0.0.1:8787). **Talk** starts a conversation, **Features** shows what the hardware can run, and **Agents** lists the protocols. [Operator guide](docs/GUIDE.md) · [Commands](docs/CLI.md) · [Stop the demo](docs/GUIDE.md#11-stop-and-reset)

> [!IMPORTANT]
> There is no factory passphrase. A fresh loopback listener allows local development access. Other bind addresses require authentication immediately. [Enroll locally](docs/LEARN.md#2-initial-passphrases) before forwarding traffic, including through a local reverse proxy.

## Boot without a model

**Core** starts with no model download. [Build the Core image](docs/DOCKER.md#build-core), then ask the machine how much disk space it has.

```sh
docker run --rm --platform linux/arm64 useless-os:core do disk.read
```

Core can run a named action immediately. Ask for a natural-language diagnosis and it returns `inference_unavailable` until you [connect a provider](docs/LLM.md#configure-remote). For on-device reasoning, use the local image below.

## Run Qwen in Docker

The Local image runs Qwen3 4B with `llama.cpp`. [Download the model and build the image](docs/DOCKER.md#build) before running the development console.

```sh
docker run --rm -it --platform linux/arm64 --memory 8g useless-os:cli
```

This example discards state on exit. For another visit, [keep the home and its signed inputs together](docs/DOCKER.md#storage-and-cold-start).

| Choose a profile | What you get |
| --- | --- |
| [Development](profiles/README.md) | Try the host stub, Core, local Qwen or a configured remote provider. Explore memory, guests and operator tools. |
| [Bench](profiles/bench/policy.json) | Explicit image build. Twelve actions for inspecting the device, reading evidence and writing reports. No guests or outbound fetches. [Enroll two callers locally](docs/DOCKER.md#enroll-bench-callers) before the network trial. |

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

The agent reads signed [skills](docs/SKILLS.md) for guidance. The runtime checks who made the request, which actions the [policy](docs/POLICY.md) allows, and whether the device has capacity. [Follow a single request →](docs/HOW_IT_WORKS.md)

## Connect an agent

With the web console running, discover the device from a second terminal.

```sh
curl -fsS http://127.0.0.1:8787/.well-known/agent-card.json
```

| Interface | Use it for |
| --- | --- |
| **A2A** · `/a2a` | Ask the resident agent to investigate the log. Retrieve the task by ID. |
| **ACP** · `/acp` or `useless acp` | Keep a conversation open from an editor. |
| **A2C** · `/a2c` | Stage a file or retrieve the report directly with a named action. |

Use the same named enrollment to stage, investigate and retrieve. A second enrollment gets a separate workspace. [Protocol examples](docs/LEARN.md#6-call-the-device-as-an-external-agent) · [Access rules](docs/POLICY.md#caller-routes)

## Explore the project

| I want to… | Start here |
| --- | --- |
| Understand boot, memory and recovery | [Architecture](docs/architecture.md) · [State](docs/STATE.md) · [Trust](docs/TRUSTED_SOURCE.md) |
| Build a device | [Models](docs/LLM.md) · [Docker](docs/DOCKER.md) · [ISO, VM and Pi](docs/IMAGE.md) |
| Evaluate the project | [Tests](docs/TEST.md) · [Limits](docs/LIMITS.md) · [Pilot](docs/PILOT.md) · [Evidence](docs/RELEASE_READINESS.md) |

## License

Free for non-commercial use under the [license](LICENSE). Commercial use requires prior written permission from Ruwan Geeganage.
