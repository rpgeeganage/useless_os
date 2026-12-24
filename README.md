<h1 align="center">
  <img src="docs/logo-banner.png" alt="Useless OS" width="560">
</h1>

<p align="center">
  <strong>The dog sleeps. The machine remembers.</strong><br>
  A Debian computer for an AI agent, with persistent memory and a signed action policy.
</p>

<p align="center">
  <a href="#quickstart"><strong>Quickstart</strong></a> ·
  <a href="#why-did-the-test-stop">Example investigation</a> ·
  <a href="#choose-a-build">Docker and images</a> ·
  <a href="docs/INDEX.md">Docs</a> ·
  <a href="docs/RELEASE_READINESS.md">Experimental · Release status</a>
</p>

**Give your AI agent a computer of its own.** Other agents can call a tool directly to check free disk space or ask the resident agent to investigate a problem and write a report. You decide which actions the machine permits.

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

## Quickstart

Clone the project once, then pick either example. Both work without a model or API key.

```sh
git clone https://github.com/rpgeeganage/useless_os.git
cd useless_os
```

### Preview the bench case

With Python 3.12, run the offline demo from the repository root.

```sh
python3 examples/bench/client.py --dry-run
python3 scripts/bench_eval.py --dry-run
```

The client prints the request plan. The evaluator checks 100 case definitions and their fixtures. Neither calls a model. [Walk through the investigation →](examples/bench/README.md)

### Try the development host

**Hide the treats and see if the machine remembers.** Use a current stable Cargo toolchain on macOS or Linux. Run these commands in one terminal. The temporary copy keeps the signature created by `init` out of your checkout.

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

Look for `remembered treats`, then a search result containing **Top shelf, behind the oats.** The host stub echoes chat prompts. The `do` commands read and write real storage, so the note survives the second boot.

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

## Choose a build

| I want to… | Start here | What runs |
| --- | --- | --- |
| Run actions without model weights | [Core](docs/DOCKER.md#build-core) | Direct actions such as `disk.read`. Add a [remote provider](docs/LLM.md#configure-remote) for reasoning. |
| Keep inference on the device | [Local](docs/DOCKER.md#build) | Qwen3 4B with `llama.cpp` in a development container. |
| Restrict the agent to bench work | [Bench](docs/DOCKER.md#profiles) | Twelve actions, local inference and [local caller enrollment](docs/DOCKER.md#enroll-bench-callers). |
| Boot a virtual machine | [ISO and disk builds](docs/IMAGE.md) | Debian with the selected appliance inputs. Check [tested targets](docs/RELEASE_READINESS.md) before choosing hardware. |

For a persistent container, [keep both volumes](docs/DOCKER.md#storage-and-cold-start). One holds the device's state. The other holds the inputs it signed.

## Connect your own agent

Keep one named enrollment across protocols so the file follows the caller. Try the [reference client](examples/bench/client.py) with a working model and a second enrollment to check isolation.

| Step | Interface | What to check |
| --- | --- | --- |
| 1. Stage | **A2C** · `file.write` | The caller wrote `run-27.log`. |
| 2. Investigate | **A2A** · `SendMessage` | Keep the task ID and inspect its final state. |
| 3. Collect | **A2C** · `file.read` | Retrieve `report-27.txt` and compare it with the log. |
| 4. Check isolation | **A2C** · second caller | Verify that a different, authenticated caller cannot read the report. |

For an editor conversation, use **ACP** over `/acp` or `useless acp`. [Protocol examples](docs/LEARN.md#6-call-the-device-as-an-external-agent) · [Trace a request](docs/HOW_IT_WORKS.md) · [Caller permissions](docs/POLICY.md#caller-routes)

## Help test Useless OS

**The [release is on hold](docs/RELEASE_READINESS.md).** Check the results for the revision you're running and read the [current limits](docs/LIMITS.md). Use a fresh, disposable home and new test callers for live evaluations. Earlier versions of the evaluator clear caller workspaces.

A useful first contribution is a small, anonymized log where the obvious diagnosis is wrong. Include the expected answer and the lines that support it. For a bug report, include the commit, profile, steps and observed result. Leave out tokens, passphrases and private logs.

[Operator guide](docs/GUIDE.md) · [Commands](docs/CLI.md) · [Architecture](docs/architecture.md) · [Tests](docs/TEST.md) · [Open work](docs/DEVELOPMENT_PLAN.md)

## License

Useless OS is [free for non-commercial use](LICENSE). Commercial use requires prior written permission from Ruwan Geeganage.
