<h1 align="center">
  <img src="docs/logo-banner.png" alt="Useless OS" width="560">
</h1>

<p align="center">
  <strong>Every AI agent deserves its own computer.</strong><br>
  Your hardware. Your intelligence. Your rules.
</p>

<p align="center">
  <a href="#quickstart"><strong>Quickstart</strong></a> ·
  <a href="#give-your-agent-its-own-computer">Agent setup</a> ·
  <a href="#choose-a-build">Build a device</a> ·
  <a href="#connect-your-own-agent">Connect an agent</a> ·
  <a href="docs/INDEX.md">Docs</a> ·
  <a href="docs/EVALUATION.md">Evaluate</a>
</p>

**Useless OS gives an AI agent a Debian computer of its own.** It can keep files and memory between sessions, use a local model or a configured provider, and answer requests from other agents. You choose which actions the device permits.

Agents discover a typed capability contract before they act. The contract describes the target scope and exposes operations such as `storage.files`, `system.health` and `jobs` without asking the agent to learn Debian commands. This capability contract is current `main` work after the published `v0.1.2` release. See the [current status](docs/CURRENT_STATUS.md), [Debian agent API](docs/DEBIAN_AGENT_API.md) and [coding-agent handover plan](docs/AGENT_CAPABILITY_PLAN.md).

The same boundary now includes an experimental [agent deployment API](docs/AGENT_DEPLOYMENT.md). An agent, or another skill handing it a request, can ask the computer to start, inspect, stop and collect logs from a reviewed agent or local service artifact without learning `systemd`, Docker or host-specific process commands. The contract is designed for small Debian devices such as Raspberry Pi as well as Debian cloud VMs, provided the artifact matches the host architecture. The artifact is still staged by an operator, and it is not verified or sandboxed by this first implementation. A managed remote SaaS deployment still needs a provider adapter.

## Why give an agent a computer?

A developer can close their laptop while a test runs in the lab. The logs stay on the test rig, where a resident agent can read them. Other agents can ask that machine for a measurement, an investigation or a saved report.

| Another agent asks… | What the machine can do |
| --- | --- |
| “How much space is left?” | Call `disk.read` directly, without a model call. |
| “Why did the test stop?” | Use a configured model to inspect the log and write a [report you can check](#why-did-the-test-stop). |
| “Can I get that report tomorrow?” | Retrieve the saved file from the same caller's workspace when the device keeps its state. |

A signed policy limits the available actions. The runtime also checks the caller, how they connected and the resources available. [How a request works](docs/HOW_IT_WORKS.md) · [Current limits](docs/LIMITS.md)

## Give your agent its own computer

Point your agent at [SKILL.md](SKILL.md) in a checkout you trust. Give it your device URL or authorize a local Docker build. Try this prompt with a running device on loopback.

> Read SKILL.md. Connect to http://127.0.0.1:8787 as scout. Send me the pairing request and wait for approval. Then write a test file, read it back and tell me what you verified.

You [approve the request on the device](docs/AGENT_SETUP.md#approve-on-the-device). The agent keeps its credentials on its own machine. It can also [review its own work](skills/evaluation/SKILL.md) if you opt in.

**Need the image first?** In this checkout, [ask your agent to prepare one](docs/AGENT_SETUP.md#prepare-an-image). It can [download and verify a Core release](skills/download-release/SKILL.md), [pull from GHCR](skills/pull-core/SKILL.md), [build a Docker image](skills/build-docker/SKILL.md) or [package an ISO, VM or Pi disk](skills/build-images/SKILL.md). These client guides were added after v0.1.2. You decide when to run the image.

## Quickstart

Clone the project and use a reviewed checkout. The published release and current `main` work have different feature sets. Both examples run from the repository root without a model or API key.

```sh
git clone https://github.com/rpgeeganage/useless_os.git
cd useless_os
```

### Try the development host

**The dog sleeps. The machine remembers.** On macOS or Linux with a current stable Cargo toolchain, check real disk space, hide the treats and boot again. Keep this terminal open. The copy of `trusted` matters because `init` signs the directory you give it.

```sh
cargo build --locked
DEMO=$(mktemp -d)
cp -R trusted "$DEMO/trusted"
target/debug/useless --home "$DEMO/home" --trusted "$DEMO/trusted" init
target/debug/useless --home "$DEMO/home" boot
target/debug/useless --home "$DEMO/home" do disk.read
target/debug/useless --home "$DEMO/home" do memory.write treats --text "Top shelf, behind the oats."
target/debug/useless --home "$DEMO/home" boot
target/debug/useless --home "$DEMO/home" do memory.find oats
```

Look for a disk-space reading, `remembered treats` and then **Top shelf, behind the oats.** The `do` commands use the machine's storage directly. Chat on this host starts with a test driver that echoes prompts.

<details>
<summary><strong>Open the web console and discover the agent</strong></summary>

Keep using the same terminal so `DEMO` points to the home you just created.

```sh
target/debug/useless --home "$DEMO/home" web --listen 127.0.0.1:8787
```

Open [the console](http://127.0.0.1:8787). Try **Talk**, explore **Features**, or inspect the public agent card from a second terminal.

```sh
curl -fsS http://127.0.0.1:8787/.well-known/agent-card.json
```

A fresh loopback home allows local access without a passphrase. Keep this demo on loopback. [Enroll locally](docs/LEARN.md#2-initial-passphrases) before forwarding traffic, including through a reverse proxy.

Press Ctrl+C in the first terminal to stop the listener. [Stop and reset the demo](docs/GUIDE.md#11-stop-and-reset)

</details>

### Preview the bench case

With Python 3.12 you can inspect the request plan and validate the 100 case definitions offline.

```sh
python3 examples/bench/client.py --dry-run
python3 scripts/bench_eval.py --dry-run
```

The model stays off during both checks. To try a real investigation, [start with one live case](docs/EVALUATION.md#2-prepare-a-disposable-device).

## Choose a build

| I want to… | Start here | What runs |
| --- | --- | --- |
| Run actions without model weights | [Core](docs/DOCKER.md#build-core) | Direct actions such as `disk.read`. Add a [remote provider](docs/LLM.md#configure-remote) for reasoning. |
| Keep inference on the device | [Local](docs/DOCKER.md#build) | Qwen3 4B with `llama.cpp` in a development container. |
| Restrict the agent to bench work | [Bench](docs/DOCKER.md#profiles) | Twelve actions, local inference and [local caller enrollment](docs/DOCKER.md#enroll-bench-callers). |
| Boot a virtual machine | [ISO and disk builds](docs/IMAGE.md) | Debian with the selected appliance inputs. Check [tested targets](docs/RELEASE_READINESS.md) before choosing hardware. |

For a persistent container, [keep both volumes](docs/DOCKER.md#storage-and-cold-start). One holds the device's state. The other holds the inputs it signed.

## Connect your own agent

Use the same named account across protocols to keep access to its files. Try the [reference client](examples/bench/client.py) with a working model and a second enrollment to check isolation.

| Step | Interface | What to check |
| --- | --- | --- |
| 1. Stage | **A2C** · `file.write` | The caller wrote `run-27.log`. |
| 2. Investigate | **A2A** · `SendMessage` | Keep the task ID and inspect its final state. |
| 3. Collect | **A2C** · `file.read` | Retrieve `report-27.txt` and compare it with the log. |
| 4. Check isolation | **A2C** · second caller | Verify that a different, authenticated caller cannot read the report. |

For an editor conversation, use **ACP** over `/acp` or `useless acp`. [Protocol examples](docs/LEARN.md#6-call-the-device-as-an-external-agent) · [Trace a request](docs/HOW_IT_WORKS.md) · [Caller permissions](docs/POLICY.md#caller-routes)

**OpenClaw integration.** Current `main` includes an experimental MCP bridge that lets an OpenClaw Gateway discover and call approved Useless OS A2C capabilities on a Debian device. The bridge has local protocol tests. The earlier peer trial used a development stub and checked messaging and authentication. A live Gateway run on your target configuration remains an evaluation task. The [OpenClaw on Debian guide](docs/OPENCLAW.md) defines the required file readback and tool trace.

## Why did the test stop?

Your test rig stops after seven minutes. The camera raised the first alarm. **Would you replace it?**

In this example, your test automation sends the resident agent a log called [`run-27.log`](examples/bench/run-27.log). **27 is the test run number.** The agent’s job is to work out which fault was still unresolved when the test stopped.

[![Timeline of sample test run 27. The camera disconnected at 02:12 and recovered at 02:13. The disk filled while saving at 02:16. The test stopped at 02:17.](docs/run-27.svg)](examples/bench/run-27.log)

<details>
<summary><strong>See the expected diagnosis</strong></summary>

The camera came back at 02:13. Calibration passed a minute later. **The disk filled while saving**, and the log records no recovery before the abort. Check available storage before replacing the camera.

Now compare [the log from test run 28](examples/bench/missing-28.log). It records a start, a temperature check and an abort. The cause is **unknown**.

These are the [run 27](examples/bench/expected/report-27.txt) and [run 28](examples/bench/expected/missing-28.txt) reference answers. Use them to check the file a model actually returns.

</details>

## Help test Useless OS

Useless OS is experimental. [Try a single case or compare two builds](docs/EVALUATION.md) at your own pace. Check [recorded results](docs/RELEASE_READINESS.md) for the revision you're using.

**Did the agent finish the job or just finish talking?** [Turn on local evaluation](docs/ONLINE_EVAL.md) to see which completed A2A tasks failed their file checks. Review a failure, keep a synthetic regression case or [let another agent check the results](docs/EVAL_API.md) with a read-only token. Collection is off by default and nothing uploads automatically.

A useful first contribution is a small, anonymized log where the obvious diagnosis is wrong. Include the expected answer and the lines that support it. For a bug report, include the commit, profile, steps and observed result. Leave out tokens, passphrases and private logs.

[Operator guide](docs/GUIDE.md) · [Commands](docs/CLI.md) · [Architecture](docs/architecture.md) · [Tests](docs/TEST.md) · [Open work](docs/DEVELOPMENT_PLAN.md)

## License

Useless OS is [free for non-commercial use](LICENSE). Commercial use requires prior written permission from Ruwan Geeganage.
