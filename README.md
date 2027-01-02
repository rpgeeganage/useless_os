<h1 align="center">
  <img src="docs/logo-banner.png" alt="Useless OS" width="560">
</h1>

<p align="center">
  <strong>Every AI agent deserves its own computer.</strong><br>
  Your hardware. Your intelligence. Your rules.
</p>

<p align="center">
  <a href="https://useless-os.github.io/">Website</a> ·
  <a href="#quickstart"><strong>Quickstart</strong></a> ·
  <a href="#give-your-agent-its-own-computer">Agent setup</a> ·
  <a href="#choose-a-build">Build a device</a> ·
  <a href="#connect-your-own-agent">Connect an agent</a> ·
  <a href="docs/INDEX.md">Docs</a> ·
  <a href="docs/EVALUATION.md">Evaluate</a>
</p>

**Useless OS presents a Debian computer as an agent.** Another agent can delegate a task with A2A or call a permitted tool with A2C. Useless OS handles the OS details. You choose which actions the device permits. Direct tools work on Core without a model. Delegated reasoning needs a configured provider or a Local build.

Give each external agent its own enrollment for separate files, history and task access. The current implementation provides [workspace isolation](docs/LIMITS.md#isolation-between-agents). Programs launched locally share the service account. Only run code you trust.

Agents can [discover the target and its capabilities](docs/DEBIAN_AGENT_API.md) before acting. The response identifies the host or container and lists the actions available to that caller. The [current status](docs/CURRENT_STATUS.md) lists what has been tested and what is still open.

**[Agent software factory](docs/SOFTWARE_FACTORY.md) · Experimental in the [latest release](https://github.com/rpgeeganage/useless_os/releases/latest) and on `main`.** A resident or paired agent can give the computer [one objective](docs/FACTORY_AUTONOMY.md) across approved projects. Check `factory.negotiate`, submit `factory.objective` and return to `factory.progress`. Useless OS can select specialists, test a fix, sign the change and roll out the verified workers together when authorized.

With [continuous delivery](docs/FACTORY_CONTINUITY.md) enabled, the next change starts from the active worker. An agent can [run a stateful service](https://useless-os.github.io/how-to/service/), measure invocations before advancing a canary and [inspect an automatic repair](https://useless-os.github.io/how-to/maintenance/). The device enforces configured budgets. These paths have [local Docker evidence](docs/validation/continuity.json).

An agent can [start from a template](https://useless-os.github.io/how-to/templates/) for an API, HTML response, worker or scheduled batch. An approved program can [check dependency updates](docs/FACTORY_MATURITY.md#schedule-maintenance) and [verify a service backup](https://useless-os.github.io/how-to/backup/). A paired agent can [measure service targets](https://useless-os.github.io/how-to/targets/) from numeric gauges.

For a single project use `factory.execute`. [Follow a refund bug](docs/FACTORY_WORKFLOWS.md) through a failed hidden check, a second attempt, signed evidence and an optional review branch. An alert can start diagnosis. Publication is a separate decision.

For a single task, [generate a Python worker](docs/SOFTWARE_FACTORY.md#ask-for-an-implementation) with `factory.solve`, [run supplied Python, Node.js, Go or Rust](docs/SANDBOX_JOBS.md) with `sandbox.run` or build and test an approved Python, Make, Rust, Go or Node.js project with `factory.submit`. Check `factory.status` or use the [reference client](examples/factory/submit.py). Inline languages, bounded workspace reuse and model generation have separate opt-ins. A project can also run tests alone without installing a worker.

An agent can [inspect a repository](docs/FACTORY_HOWTOS.md#inspect-a-repository-before-building) before building, [generate regression tests](docs/FACTORY_HOWTOS.md#guard-a-change-with-regression-tests) and require two approving reviews. A paired controller can [schedule jobs across devices](docs/FACTORY_HOWTOS.md#schedule-work-across-devices) and [promote or roll back a signed Python worker](docs/FACTORY_HOWTOS.md#promote-and-roll-back-a-worker). The [validation tracker](docs/VALIDATION.md) separates scripted trials from live systems and hardware.

**One runtime, different hardware.** [Feature flags and capacity](docs/FEATURES.md) adapt work to a device or container. Small boards can delegate sandbox work to a gateway. Larger hosts can run up to four jobs across enrollments. Choose [Docker, OpenShell or the experimental gVisor and Kata adapters](docs/OPENSHELL.md#prepare-the-device). Live gVisor, Kata and physical Pi validation remain pending. The [non-commercial license](LICENSE) applies to every configuration.

**[Verify a first job](https://useless-os.github.io/how-to/first-run/) · [Choose isolation](docs/ISOLATION.md) · [Live and physical validation](docs/VALIDATION.md)**

On a paired client, `python3 -B -m examples.factory.onboard first-run` checks the caller, policy and runtime without starting a job. Add `--demo check-first` to run a fixed calculation and verify cleanup. A resident agent can start with `do factory.onboard first-run`.

An agent can [create a project from an approved requirement](https://useless-os.github.io/how-to/application/), [preview dependencies and costs](https://useless-os.github.io/how-to/planning/) and wait for a completion event. Choose [SQLite, PostgreSQL or MySQL](docs/FACTORY_APPLICATIONS.md#choose-storage) for service records. [Move a verified application](https://useless-os.github.io/how-to/transfer/) between prepared devices with fresh checks at the destination.

For a proposed fix, an agent can [check an approved reference](docs/PR_VERIFICATION.md#paired-or-resident-agent) without receiving private cases. The operator prepares the [verifier host](docs/VERIFIER_HOST.md). The [trial worksheet](docs/PR_TRIAL.md) covers measuring missed defects and false alerts.

[Browse the factory how-tos](https://useless-os.github.io/how-to/) or [read them in this checkout](docs/FACTORY_HOWTOS.md). Try the [local model trial](docs/FACTORY_HOWTOS.md#delegate-a-fix-to-a-local-model), verify the [worker and dependency inventory](docs/FACTORY_HOWTOS.md#inspect-the-signed-patch), [recover an interrupted check](docs/FACTORY_HOWTOS.md#recover-an-interrupted-job) or [prepare a GitHub draft](docs/FACTORY_HOWTOS.md#turn-an-issue-into-a-draft).

**Before you start.** Take the [latest release](https://github.com/rpgeeganage/useless_os/releases/latest) or use `main`. The experimental factory needs a [prepared device](docs/AGENT_SETUP.md#prepare-a-factory-device). An external agent requests pairing and the device owner approves locally. A resident agent uses its existing authorized session.

**Give the task to an agent.** On the website, select [Agent view](https://useless-os.github.io/agents/#how-to-use) beside GitHub. Opening it from a how-to selects that guide. Choose **Check access only** or **Complete the task**, select **Copy brief** and paste it into your agent’s chat with the outcome you want. [Try a read-only check](https://useless-os.github.io/agents/?task=first-run&mode=check#brief) or open [Sandbox](https://useless-os.github.io/#factory-request) for code examples.

Agents can start from the [public directory](https://useless-os.github.io/agents/index.json). Check [preflight](skills/factory-preflight/SKILL.md) on the paired device. Run `python3 -B examples/factory/submit.py --tasks` offline for the [task index](src/factory/tasks.json). With `USELESS_OS_PROFILE` set to a [paired profile](docs/AGENT_SETUP.md#request-a-workspace), run `python3 -B examples/factory/submit.py --preflight`. A resident agent uses `factory.discover` and `skill.read`. The agent can [check separation](skills/check-isolation/SKILL.md), [follow the job](skills/factory-observability/SKILL.md) and [verify signed changes](skills/verify-change/SKILL.md) without opening the console.

Use the [software factory skill](skills/software-factory/SKILL.md) to submit work. Agents can [export scoped metrics](docs/FACTORY_HOWTOS.md#export-factory-metrics) as JSON or Prometheus gauges. Operators can [follow jobs in the console](docs/GUIDE.md#monitor-the-factory), check the runtime, open dashboards and retry cleanup without seeing private code or output.

Use a `SKILL.md` to [define a role](docs/SOFTWARE_FACTORY.md#define-a-role). Small devices can use a remote gateway or a prebuilt native worker with service permissions. Long-running services use the [local deployment API](docs/AGENT_DEPLOYMENT.md).

## Why give an agent a computer?

A developer can close their laptop while a test runs in the lab. The logs stay on the test rig, where a resident agent can read them. Other agents can ask that machine for a measurement, an investigation or a saved report.

| Another agent asks… | What the machine can do |
| --- | --- |
| “Can you test this worker and run it on my log?” | [Submit a project](docs/SOFTWARE_FACTORY.md#run-a-project) and return the failing test names, verification result and cleanup status. |
| “How much space is left?” | Call `disk.read` directly, without a model call. |
| “Why did the test stop?” | Use a configured model to inspect the log and write a [report you can check](#why-did-the-test-stop). |
| “Can I get that report tomorrow?” | Retrieve the saved file from the same caller's workspace when the device keeps its state. |

A signed policy limits the available actions. The runtime also checks the caller, how they connected and the resources available. [How a request works](docs/HOW_IT_WORKS.md) · [Current limits](docs/LIMITS.md)

## Give your agent its own computer

Useless OS is agent-native. Give your agent the [setup skill](SKILL.md) in a trusted checkout of the latest release or `main`. It can plan a local Docker build or connect to an existing computer, request its own workspace and check its work after you approve. [Try the guided console demo](https://useless-os.github.io/#demo).

Try this prompt with a running device on loopback.

> Read SKILL.md. Connect to http://127.0.0.1:8787 as scout. Send me the pairing request and wait for approval. Then write a test file, read it back and tell me what you verified.

You [approve the request on the device](docs/AGENT_SETUP.md#approve-on-the-device). The agent keeps its credentials on its own machine. It can also [review its own work](skills/evaluation/SKILL.md) if you opt in.

**Need the image first?** In this checkout, [ask your agent to prepare one](docs/AGENT_SETUP.md#prepare-an-image). It can [download and verify a Core release](skills/download-release/SKILL.md), [pull from GHCR](skills/pull-core/SKILL.md), [build a Docker image](skills/build-docker/SKILL.md) or [package an ISO, VM or Pi disk](skills/build-images/SKILL.md). You decide when to run the image.

## Quickstart

Clone the project and use a reviewed checkout. Current `main` can contain work that is newer than the published release. Both examples run from the repository root without a model or API key.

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

Open [the console](http://127.0.0.1:8787). Try **Talk**. Open **Factory** for [job activity and dashboard links](docs/GUIDE.md#monitor-the-factory). In the [current console](docs/GUIDE.md#web-console), **Features** shows A2C discovery separately from hardware capacity. Inspect the public agent card from a second terminal.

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
