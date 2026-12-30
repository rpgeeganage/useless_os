# Software factory how-tos

**Experimental on main.** Give a resident or paired agent the goal, inputs and scope of authorization. An agent can execute routine work, poll, verify and report cleanup without a console. Initial trust, new source approvals and changes to policy belong to the device owner or a separately authorized maintainer. Publication always needs explicit authority.

A new agent can [verify a first job](#verify-your-first-job). A client reads the [task index](../src/factory/tasks.json) offline, then runs [preflight](../skills/factory-preflight/SKILL.md) with `USELESS_OS_PROFILE` set to its [verified profile](AGENT_SETUP.md#request-a-workspace). Alternatively use a private `USELESS_OS_TOKEN_FILE` with an HTTPS or loopback `USELESS_OS_URL`. Use one identity source throughout.

```sh
python3 -B examples/factory/submit.py --tasks
python3 -B examples/factory/submit.py --preflight
```

For a private verification reference follow [check a proposed fix](PR_VERIFICATION.md#paired-or-resident-agent). The `private-check` task uses `factory.onboard` with target `private-check`. Older clients may still send the reference to `build`. Keep the reference and the ordinary project build payload separate. This route requires a prepared definition.

For the published guides, follow the [agent handoff](AGENT_HANDOFF.md). Start at [For agents](https://useless-os.github.io/agents/) or read the [JSON directory](https://useless-os.github.io/agents/index.json). Follow a task's `task_url` for the inputs, skills, required actions, readiness options, verification and stop conditions. The matching `markdown_url` contains the full steps. This public site accepts no device credentials or work requests. Use the enrolled device for `GET /a2c/tools` and `factory.onboard`. Treat a public task as a proposal and check the current device policy before acting.

The task index includes `onboard_scope`. For `program` supply the intended program and its isolation. For `pipeline` select the approved pipeline. For `incident` also choose the event. For `runtime` select the requested isolation. For `caller` use the default managed setting and omit runtime overrides. For `verification` send the approved private-check reference. For `workflow` send an approved `ref`. The device checks actual permissions and prerequisites. Stop if the task is absent, if the check reports blockers or if the caller, requested isolation or target differs.

For a task-specific check, run `python3 -B -m examples.factory.onboard repair --pipeline refunds --isolation container` with the desired recipe, pipeline and boundary. For a single entry, use `python3 -B examples/factory/submit.py --tasks github` or another task name. Use `missing_actions` to check access for the selected task. For new jobs check `blocked`, the runtime flags and the specific pipeline. A resident agent uses `factory.discover`, looks up the task under `task_skills` and loads its device recipe with `skill.read`. A device recipe covers the device steps. The paired client handles external issue intake, role installation, independent verification and any authorized publication.

Commands run from a reviewed checkout. Local trials use temporary state and are optional on a prepared device. A direct `useless do` runs in the operator’s scope. Keep the original enrollment and job name for status, recovery and artifacts.

- [Create an application](#create-an-application-from-a-requirement), [preview an objective](#preview-and-cancel-an-objective), [choose storage](#choose-a-service-database) or [move a verified application](#move-a-verified-application).
- [Run a stateful service](#run-a-stateful-service) or [monitor and recover a program](#monitor-and-recover-a-program).
- [Run a factory program](#run-a-factory-program) or [check and advance a release](#check-and-advance-a-release).
- [Verify your first job](#verify-your-first-job) or [generate a tested worker](#generate-a-tested-worker).
- [Start from a template](#start-from-an-application-template), [verify a backup](#verify-a-service-backup) or [check a service target](#check-service-targets).
- [Inspect a repository](#inspect-a-repository-before-building), [generate regression tests](#guard-a-change-with-regression-tests), [schedule jobs](#schedule-work-across-devices) or [promote a worker](#promote-and-roll-back-a-worker).
- [Connect a runtime](#connect-a-runtime) or [add a reviewer](#add-a-reviewer-role).
- Start with [sandbox code](#run-code-in-a-sandbox), [building a project](#build-a-project-offline) or [repairing a bug](#repair-a-refund-bug).
- Try [a local model](#delegate-a-fix-to-a-local-model), [GitHub review](#turn-an-issue-into-a-draft) or [incident intake](#turn-an-alert-into-a-proposal).
- Verify [the evidence](#inspect-the-signed-patch), [interrupted work](#recover-an-interrupted-job), [metrics](#export-factory-metrics), [observability](#follow-a-job-across-stages) and [isolation](#check-sandbox-isolation).

## Verify your first job

Give a new agent the address of a prepared device. Check its permissions, run one fixed calculation and reconnect to confirm the result.

### Request a profile

Use a device and client from v0.2.0 or later reviewed sources. Earlier releases predate the experimental software factory. If you need a device, start with [factory setup](AGENT_SETUP.md#prepare-a-factory-device).

Start in a reviewed checkout with a fresh client profile. Set `USELESS_OS_URL` to the trusted HTTPS or loopback device address. Use this profile throughout and leave any separate token file unset.

```sh
python3 -B -m examples.factory.onboard --profile scout \
  --url "${USELESS_OS_URL:?Set USELESS_OS_URL}"
```

If the response says `needs_approval`, share only the pairing details with the [authorized maintainer](AGENT_SETUP.md#approve-on-the-device). Repeat the same command after approval. A paired agent can use its existing profile.

### Check before execution

After pairing, confirm that the intended caller can discover `factory.onboard`. Require `ready: true` and the intended backend. A resident agent can ask the same question in its own session. This checks the caller, runtime and inline permission without starting a job.

```text
do factory.onboard first-run
```

### Verify and reconnect

The paired agent can now run the built-in arithmetic example. Run these commands separately after approval. Choose a fresh name and keep it for the second command. The second process reads the existing job.

```sh
python3 -B -m examples.factory.onboard --profile scout --demo check-first
USELESS_OS_PROFILE=scout python3 -B examples/factory/submit.py check-first --resume
```

For a resident agent, use the [sandbox example](#run-code-in-a-sandbox) in the same session.

> Check for answer `42`, `passed: true` and `cleanup: clear`. The saved job should report the same backend and `verified: true`.

> Stop on a missing permission or blocked runtime. Report `blocked` and `missing_actions`. After a timeout, check the same job name before retrying.

## Run code in a sandbox

Run Python, Node.js, Go or Rust with tests and expected output. A fresh sandbox is the default. A bounded session can keep working files across related jobs.

### Check the device

For this Python example the maintainer needs a [prepared runtime](OPENSHELL.md#prepare-the-device), permission for `sandbox.run` and explicit `inline_python` opt-in. Use A2A for a resident request. Send this as one turn.

```text
do sandbox.status
```

Look for `connected`, `jobs_eligible` and `inline_python`. The last two must be true. No model is needed for an explicit tool request.

For [other languages and reusable sessions](SANDBOX_JOBS.md), ask `factory.onboard` for the language and desired isolation. A caller that accepts several routes can supply ordered candidates. Pin the selected isolation on submission. For example, check Node.js on a container before running the next example.

```text
do factory.onboard sandbox {"language":"node","isolation":"container"}
```

### Choose one caller

From the same resident session, send the following turn. The device supplies the OS operations.

```text
do sandbox.run answer-demo {"python":"print(6 * 7)","expect":"42"}
```

Alternatively, use a [paired agent](AGENT_SETUP.md#request-a-workspace) with its own device token. The client checks the available tools and polls the job over A2C.

```sh
printf '%s\n' '{"python":"print(6 * 7)","expect":"42"}' |
  python3 -B examples/factory/submit.py answer-demo
```

For an approved Node.js runtime, a resident agent can send this separate job instead of the Python example.

```text
do sandbox.run add-node {"language":"node","code":"console.log(6 * 7)","tests":"require('node:test')('multiply',()=>require('node:assert').equal(6*7,42))","expect":"42","isolation":"container"}
```

### Check the answer

Starting with a goal instead of code? With a model and `generate_python` enabled, [ask for an implementation](SOFTWARE_FACTORY.md#ask-for-an-implementation) using `factory.solve`, tests and expected output.

For a resident request, ask for the report in a new turn using the original job name (`add-node` for Node.js). For the paired client, read its final JSON. Use a new name if you change the program.

```text
do factory.status answer-demo
```

The multiplication examples expect `42`. For your own code, set `expect` to the output you need before submitting. A retained session is still open.

> Check for `completed`, output that matches the expected output you supplied, `verified: true` and `cleanup: clear` after the final run.

> Stop if the runtime is unavailable or inline code is disabled. Ask for an approved project build or check [runtime settings](OPENSHELL.md#enable-jobs-and-monitoring).

## Generate a tested worker

Give a model a goal and a test you wrote independently. Have the device run the candidate and check the answer in a fresh sandbox.

### Check inference and execution

The paired agent checks generation, device policy and model configuration. A resident agent can send `do factory.onboard solve`. See [generation settings](SOFTWARE_FACTORY.md#ask-for-an-implementation) before sharing a goal with a provider.

```sh
python3 -B -m examples.factory.onboard solve
```

### Define success first

Use this request as the text for `factory.solve` with a fresh job name. A paired agent can save the JSON as `add.json`. Keep secrets out of the goal, code and tests.

```json
{
  "goal": "Implement add(a,b) and print the sum of two integers from stdin.",
  "tests": "import unittest, worker\nclass Check(unittest.TestCase):\n    def test_add(self): self.assertEqual(worker.add(2,3),5)",
  "input": "15 27",
  "expect": "42"
}
```

### Run and inspect the solution

Submit once and wait for the terminal report. After a failed test or answer, the device can ask for one correction. Read `factory.status` using the original identity and name to recover the source.

```sh
python3 -B examples/factory/submit.py add-worker < add.json
```

> Check for `verified: true`, `cleanup: clear` and the expected output. Review the returned `solution` before reuse.

> Stop if inference is unavailable, policy blocks generation or the checks still fail. Keep the test intact.

## Connect a runtime

Pick where the agent’s code will run. Use the same job API on a small Debian board, a development container or a larger server.

### Inspect device capacity

The paired agent checks the approved connection first. On a connected device, skip configuration and use the live probe.

```sh
python3 -B examples/factory/submit.py --preflight
```

For setup, an authorized local agent can run these commands on the device with the intended state directory. Check the hardware tier, available slots and limiting reasons. [Feature settings](FEATURES.md#reduce-optional-features) can reduce work further. A remote gateway can keep the build off a small machine.

```sh
useless do capacity.read
useless do factory.discover
```

### Configure one engine

If setup is required, an authorized maintainer agent chooses [local Docker](OPENSHELL.md#local-docker), an [OpenShell gateway](OPENSHELL.md#openshell-gateway), [gVisor](OPENSHELL.md#gvisor) or [Kata](OPENSHELL.md#kata-microvms). For OpenShell, install the CLI, authenticate the gateway, confirm a compute driver and prepare the worker image on its engine. Retire active environments before changing an existing profile.

Put this example in `factory/runtime.json` under the device state directory. Replace the gateway, preloaded image and approved source with your own. This profile keeps inline Python off. The device handles gateway operations for the caller.

```json
{"backend":"openshell","gateway":"openshell","image":"useless-worker:local","repositories":["local:refunds"]}
```

### Confirm the connection

Request `sandbox.status` on A2C or use the local command. The Factory console shows the default status. An operator can choose an explicit route and use Check runtime without starting a job. An agent can check one [isolation requirement](ISOLATION.md) independently of the default. A maintainer can [link a runtime dashboard](GUIDE.md#connect-dashboards) in `factory/interfaces.json` when a separate web interface exists.

```sh
useless do sandbox.status
```

If the chosen runtime is OpenShell, check the gateway route. For a particular task such as a repair, also include the approved pipeline name.

```sh
python3 -B -m examples.factory.onboard runtime --isolation gateway
```

> Check the selected backend, `status: connected` and `jobs_eligible: true`. Run the [sandbox checks](#check-sandbox-isolation) before relying on a new machine.

> Stop on a missing engine, unavailable compute driver or disabled feature. The device never switches to a host shell. Physical Pi validation remains pending.

## Inspect a repository before building

Find out whether the selected sandbox can build a repository. Get a proposed pipeline without running project code.

### Choose the source and boundary

Use the verified profile for a device with an approved repository. Set `REPO` and `REVISION` to its approved name and full lowercase Git revision. A resident agent checks `do factory.onboard prepare {"isolation":"container"}`.

```sh
python3 -B -m examples.factory.onboard prepare --isolation container
```

### Inspect once

Use a fresh name. This example encodes the environment values as JSON. It checks the pinned archive in a disposable sandbox, looks for build files and tools and reports offline dependencies.

```sh
python3 -B -c 'import json,os; print(json.dumps(dict(repo=os.environ["REPO"],revision=os.environ["REVISION"],isolation="container")))' |
  python3 -B -m examples.factory.project survey
```

A resident agent sends `factory.prepare` with the same JSON text and reads `factory.status` using the same name. Multiple builders require an explicit `build` choice. Pick a request from `preparation.prepare_options` for a nested project or builder. Review `adaptation` for missing worker files and possible entry points. A skill name is an untrusted hint. Check `preparation.onboarding.matches` for exact owner-approved programs. Recheck the returned program and isolation with `factory.negotiate`.

### Choose the next step

To run a known task, include `task` and `expect` in the request and use `--run` with a fresh name. The client passes the inspected archive digest into the [offline build](#build-a-project-offline). For changes, send the draft to an authorized maintainer agent for [independent cases and approval](FACTORY_OPERATIONS.md#prepare-a-project).

> Check `preparation.ready`, `source_sha256`, the selected builder, missing tools, test command and clear cleanup. The example records `inspect-survey`.

> Stop on `preparation_blocked`, missing dependencies or an unexpected source. Readiness alone cannot prove that a project builds.

## Start from an application template

Give an agent a working example for an API, an HTML page, a background worker or a scheduled job. Inspect the project before authorizing its first deployment.

### Choose the contract

Use `api` for a counter, `web` for an escaped HTML response, `worker` to remove duplicate values or `scheduled` to summarize a batch. These Python starters use the agent API. They open no public port. Choose a new directory.

```sh
python3 -B -m examples.factory.scaffold create api counter counter-kit
```

### Inspect the proposed project

Have the authorized maintainer agent stage only `counter-kit/project` as an [approved archive](OPENSHELL.md#public-and-local-sources). Keep the proposal and private checks outside it. Use the approved `REPO`, `REVISION` and `ARCHIVE_SHA256` from the maintainer. Select a fresh inspection name.

```sh
python3 -B -m examples.factory.onboard templates --isolation container
python3 -B -c 'import json,os; print(json.dumps(dict(repo=os.environ["REPO"],revision=os.environ["REVISION"],isolation="container")))' |
  python3 -B -m examples.factory.project counter-intake > prepared.json
python3 -B -m examples.factory.scaffold draft counter counter-review --kind api --sha256 "$ARCHIVE_SHA256" < prepared.json
```

### Deliver the reviewed change

Have the maintainer check the [owner files](FACTORY_MATURITY.md#start-a-project), add independent cases and authorize the program. Check readiness for [program delivery](#run-a-factory-program). Use a fresh operation name. After a successful deployment, [start the service](#run-a-stateful-service) using the generated `start.json` and send `request.json` once.

```sh
python3 -B -m examples.factory.onboard program --program counter --isolation container
python3 -B -m examples.factory.program submit counter-first --isolation container < counter-kit/proposal.json
```

> Check the archive digest, exact isolation, successful tests and accepted release. The first sample counter write should return a total of seven.

> Stop on any mismatch, missing owner approval or uncertain result. Reconnect by the original operation name before continuing.

## Build a project offline

Run a Python, Make, Rust, Go or Node.js project against a known input. The agent supplies a source and task. The device selects the build commands.

### Prepare the tools

On a prepared device, the paired agent checks `sandbox.status` for its builder and goes straight to submission. For an optional local trial, an authorized setup agent on a development machine with Cargo, Git, Python and a local Docker engine can build the larger image. Image preparation can download packages. The jobs themselves run offline. Use the same [engine socket](OPENSHELL.md#local-docker) as the service.

```sh
cargo build --locked
docker --host unix:///var/run/docker.sock build --target toolchains \
  -t useless-tools:local -f examples/factory/Dockerfile examples/factory
```

### Test five builders

This test stages the [example projects](../scripts/language_smoke.py) on a temporary device. Rust uses a locked Cargo project with a `worker` binary. Go compiles the root command. Node checks `worker.js` and runs `test_worker.js`. Python and Make process a sample log.

```sh
python3 -B scripts/language_smoke.py --image useless-tools:local --evidence
```

### Submit your project

On a paired device, use a [staged source](OPENSHELL.md#public-and-local-sources) allowed by the operator. For [tests without installation](SANDBOX_JOBS.md#test-an-approved-project-without-an-installation), set `test_only` to true at preflight and submission and omit `task` and `expect`. This example assumes the same archive layout as the test. Set `REVISION` to the full pinned revision and use a fresh job name. The client reads the backend from the device.

```sh
python3 -B examples/factory/submit.py totals-go <<JSON
{"source":{"repo":"local:projects","revision":"${REVISION:?Set REVISION}","build":"go","subdir":"go"},"task":"50 -8","expect":"42"}
JSON
```

> Check that each local example prints `passed and removed` and `verified worker fingerprint`. The Go job should return `42`, a verified result and clear cleanup.

> Stop on a missing compiler or dependency. Prepare the [worker contract](OPENSHELL.md#worker-contract) in the image or vendor dependencies before starting another job.

## Repair a refund bug

A sale of 50 and a refund of 8 should total 42. Reproduce the bug, watch a plausible fix fail and collect the change that passes.

### Run the local example

A paired agent with the prepared pipeline can start at the next step. For a disposable local trial use a checkout with Cargo, Git, curl, Python and [local Docker](OPENSHELL.md#local-docker). Build the small worker image on the service engine. The test uses temporary device state, a local bare Git destination and scripted loopback agents.

```sh
cargo build --locked
docker --host unix:///var/run/docker.sock build -t useless-worker:local \
  -f examples/factory/Dockerfile examples/factory
python3 -B scripts/workflow_smoke.py --backend docker --image useless-worker:local
```

The original worker ignores the refund. The first scripted change adds its absolute value and produces 58. A separate check catches the error even though the project tests pass.

### Find a pipeline on your device

To keep your own result, [prepare the refunds pipeline](FACTORY_WORKFLOWS.md#prepare-a-pipeline) on a persistent device and use a paired caller. The temporary test deletes its own state. Confirm that `refunds` allows `worker.py` and has no unmet requirements.

```sh
python3 -B examples/factory/submit.py --discover
```

### Supply the change

The default example accepts proposed files without a model. Send complete text for each changed file. A configured builder can also work from a goal alone.

```sh
python3 -B examples/factory/submit.py fix-refunds <<'JSON'
{"pipeline":"refunds","goal":"Count signed sales.","files":{"worker.py":"import sys\ndef total(items):\n    return sum(items)\nif __name__ == '__main__':\n    print(total(map(int, sys.stdin.read().split())))\n"}}
JSON
```

> Check for `verification: passed`, `verified: true` and `cleanup: clear`. Read the [signed evidence](#inspect-the-signed-patch) before using the result.

> Stop if the device cannot reproduce the bug. Recheck the source and private cases before changing the tests.

## Run a factory program

Give one objective to Useless OS. A program groups up to four approved projects and keeps their release together when one check fails.

### Check the contract

Use `factory.negotiate` to list programs and check one by name. The examples assume a configured `refunds` program on the container route. Use your own approved name and route. Require `ready` and review `files_required`, the budget and the available checks.

```sh
python3 -B -m examples.factory.program list
python3 -B -m examples.factory.program check refunds
```

### Submit one objective

This example assumes a builder. When `continuous` is enabled the next change inherits files from the signed active release on the same workflow. Check the [snapshot and budget controls](FACTORY_CONTINUITY.md). The client pins `program_sha256` and sends `factory.objective`. If a pipeline needs changes from you, add `files` keyed by pipeline and editable path. Omit `deploy` for a proposal. To request a release, first check delivery authority and the device health policy.

```sh
printf '%s' '{"program":"refunds","goal":"Include negative refunds in totals"}' | python3 -B -m examples.factory.program submit refund-check --isolation container
```

### Reconnect to the result

Call `factory.progress` with the same operation name. Inspect the timeline and use `factory.status` and `factory.artifacts` for each job in `changes`. When enabled, `factory.memory` retains short project decisions and outcomes. A separately authorized `factory.schedule` request can start or stop routine upkeep.

```sh
python3 -B -m examples.factory.program progress refund-check
```

> Check that every change passed independent verification, the source matches the prepared archive and cleanup is clear. Verify the signed evidence before using the patch elsewhere.

> Stop on a changed contract, failed case or unknown outcome. Reconnect to the original operation before considering a new request.

## Check and advance a release

An approved program can serve verified workers on demand. Inspect the release and run a probe before asking for more traffic.

### Find the active release

Check `factory.negotiate` for the program and `factory.progress` without a target for the current caller’s releases. The first activation takes all traffic. An update can start at the percentage specified by the owner.

```sh
python3 -B -m examples.factory.program check refunds
```

### Invoke a worker

The paired client calls `factory.rollout` and follows `factory.progress`. Each invocation checks the signed worker in a fresh sandbox. Use the actual deployed pipeline name and a permitted input.

```sh
printf '%s' '{"program":"refunds","op":"invoke","pipeline":"refunds","input":"50 -8","expect":"42"}' | python3 -B -m examples.factory.program submit check-refunds --isolation container
```

### Advance a healthy canary

Ask for `check` first. Use `advance` only for an authorized, healthy candidate. When the owner enables periodic checks the running service can advance it automatically. Inspect `traffic.decision` for `collecting`, `soaking` or `ready`. A healthy probe alone cannot satisfy a configured minimum traffic sample. At the approved deadline, too few samples can trigger a checked fallback or a pause that routes all calls to the stable release. An explicit `rollback` checks the fallback before restoring it.

```sh
printf '%s' '{"program":"refunds","op":"check"}' | python3 -B -m examples.factory.program submit probe-refunds --isolation container
```

> Check the actual output, the active jobs, the candidate percentage and the latest health result. A successful probe applies to the tested cases only.

> Stop if a check fails. Inspect whether the device restored the previous release or blocked invocation. Never direct traffic to an unchecked fallback.

After an interruption read [recovery and incident status](FACTORY_CONTINUITY.md#recovery-and-incident-status) with `factory.progress` text `recovery` or `incident`.

## Run a stateful service

Keep a counter across requests while each worker runs in a fresh sandbox. The device stores the data and accepts calls through the authenticated agent API.

### Check the service contract

Use an approved program with a stable release. This example uses the [counter contract](FACTORY_CONTINUITY.md#run-a-stateful-service). Replace its names and route with the ones returned by `factory.negotiate`. Confirm the approved isolation. Require `rollout_ready` to start or call the service. For status and stop, check `service_control_ready` even if a worker cannot run.

```sh
python3 -B -m examples.factory.onboard service --program counter --isolation container
python3 -B -m examples.factory.program check counter
```

### Start after checking status

Use `factory.rollout` with a fresh operation name and `service-status` first. An authorized start applies pending additive migrations before enabling requests. The device tests the worker and the API before committing the change. Skip the second command when the service is already active.

```sh
printf '%s' '{"program":"counter","op":"service-status"}' | python3 -B -m examples.factory.program submit inspect-counter --isolation container
printf '%s' '{"program":"counter","op":"service-start"}' | python3 -B -m examples.factory.program submit start-counter --isolation container
```

### Read the saved record

Send an approved method, path and key through the same action. The example reads the orders record. A POST can change it and needs authorization for the task. Use `service-stop` to disable requests while retaining records.

```sh
printf '%s' '{"program":"counter","op":"request","api":{"method":"GET","path":"/total","key":"orders"}}' | python3 -B -m examples.factory.program submit read-orders --isolation container
```

> Check for completed status, an active service, the approved migration count and the expected output. A worker rollback leaves stored records intact.

> Stop on an unknown route, a failed probe or changed approval. After an uncertain write, read `factory.progress` with the original operation name. Never submit the write under another name.

## Verify a service backup

Keep a signed copy of a program’s records on the same device and verify it before recovery. The agent can check the backup without reading private values.

### Check access and slot

Use the original enrollment and the approved isolation. Check `service_control_ready`, `service.backup_slots` and `service.operations`. The owner configures [backup limits and restore access](FACTORY_MATURITY.md#back-up-service-records). To check an existing slot, skip creation.

```sh
python3 -B -m examples.factory.onboard backup --program counter --isolation container
python3 -B -m examples.factory.program check counter
```

### Capture only when authorized

Use a fresh operation name and an empty slot. A replacement also requires the prior `backup.sha256`. Save the returned `service.backup.sha256` independently. This backup contains records only. Keep a separate protected device backup for disaster recovery.

```sh
printf '%s' '{"program":"counter","op":"service-backup","backup":{"slot":1}}' |
  python3 -B -m examples.factory.program submit save-counter --isolation container
```

### Verify the recorded digest

Set `BACKUP_SHA256` to the saved digest. Verify the signed scope, schema and slot. Verification leaves service records unchanged. Restore replaces all records and requires separate authority, a stopped service, the same slot and the exact digest. Restart and read a known key after authorized recovery.

```sh
python3 -B -c 'import json,os; print(json.dumps(dict(program="counter",op="service-verify",backup=dict(slot=1,sha256=os.environ["BACKUP_SHA256"]))))' |
  python3 -B -m examples.factory.program submit verify-counter --isolation container
```

> Check for completed status and match the slot, digest, creation time and record count against the saved receipt.

> Stop on a changed digest, invalid signature or changed schema. Never rotate an unknown slot or restore over an active service.

## Monitor and recover a program

Find out why maintenance paused, how much work the program reserved today and whether an approved repair restored the worker.

### Find the blocked work

Use the same caller that owns the program. Check `factory.schedule` for the most recent operation, `blocked`, `reason` and `next_action`. These reads can diagnose a paused timer.

```sh
python3 -B -m examples.factory.program schedule refunds --schedule status
python3 -B -m examples.factory.program history
```

### Follow recovery

Read `factory.progress` without a target. Inspect the current release, most recent incident and repair name. A failed health check can restore a freshly tested fallback. When the owner has [enabled repair](FACTORY_CONTINUITY.md#measure-a-canary-and-recover), follow the repair operation until it finishes. A validating candidate still needs traffic and health checks. Compare `factory.metrics` reservations with the program limits.

```sh
python3 -B -m examples.factory.metrics
python3 -B -m examples.factory.program check refunds
```

For a scheduled worker, check `last_kind` and `last_status`. A [maintenance plan](FACTORY_MATURITY.md#schedule-maintenance) can also test exact dependency files, retain the active release on incompatibility and prune old snapshots.

### Resume only within the approved scope

Use `factory.negotiate` to check the isolation and new program identity. After resolving the blocker and confirming authorization, start the approved maintenance cycle. This can dispatch work immediately. Skip this command for observation alone.

```sh
python3 -B -m examples.factory.program schedule refunds --schedule start
```

> Check the next scheduled run and the last successful operation. Confirm the active worker and look for a repaired or restored incident.

> Stop if permissions changed, costs exceed the allowance or the repair failed. Report the operation and blocker without copying private inputs. Never start a second repair to bypass the limit.

## Delegate a fix to a local model

Let a planner explain the bug, a builder edit the worker and a reviewer assess the proposed change. Try the whole exchange with a synthetic issue.

### Prepare local inference

A paired agent with configured inference can go straight to the last step. For an optional trial use the small Docker worker image from [the refund example](#repair-a-refund-bug), a local `llama-server` executable and a compatible instruction model in GGUF format. Set `MODEL` to the local file. The test starts its own loopback processes.

```sh
command -v llama-server
test -r "${MODEL:?Set MODEL to your local GGUF file}"
```

### Run the three roles

The [local model trial](../scripts/model_smoke.py) runs a planner and reviewer as separate A2A services. Both use the same model as the resident builder. Only the disposable service can run the project. No hosted account or GitHub issue is required.

```sh
python3 -B scripts/model_smoke.py --model "$MODEL" --image useless-worker:local
```

### Use your own specialists

On a persistent device, check `factory.discover` for the intended pipeline and `builder`. A maintainer agent can [configure each role](FACTORY_WORKFLOWS.md#connect-specialists) and its credentials outside the checkout. A named specialist receives the task and allowed source. A model endpoint used by the resident remote driver must accept JSON object mode. Try this resident turn with the configured pipeline.

```text
do factory.execute model-refunds {"pipeline":"refunds","goal":"Include negative refunds in the sales total."}
```

> Check the plan, implementation, private checks, review and signature in the job history. The local trial reports attempts, agent calls and cleanup.

> Stop on `invalid_agent_response` or `agent_budget_exhausted`. Inspect role settings and response formats. A model’s answer still needs independent checks.

## Guard a change with regression tests

Turn public examples into Python tests, measure worker coverage and keep the acceptance cases private.

### Check the quality policy

An authorized maintainer agent sets [the coverage and review rules](FACTORY_OPERATIONS.md#require-quality-checks) in a Python pipeline. Set `PIPELINE` to its name. Check the editable paths before submitting a test file.

```sh
python3 -B -m examples.factory.onboard quality --pipeline "${PIPELINE:?Set PIPELINE}" --isolation container
```

### Generate a regression

For a worker that sums signed amounts, send public input and output pairs to the generator. It returns a file map with `test_generated.py`. The generator reads data only.

```sh
printf '%s\n' '[{"input":"20 -5","expect":"15"},{"input":"4 6","expect":"10"}]' |
  python3 -B -m examples.factory.regression
```

### Verify the change

Combine this map and your proposed `worker.py` in the `files` object of [the repair request](#repair-a-refund-bug). Only include authorized paths. Use `factory.execute` once and read `factory.status`. Each configured reviewer must approve. A disagreement can trigger a correction within the original budget.

> Check `coverage_percent` against the device minimum. Require the expected `review_votes`, `verification` equal to `passed`, a [signed patch](#inspect-the-signed-patch) and clear cleanup.

> Stop on a missing gate, rejected review or failing example. Coverage measures lines reached in the test process. It cannot establish correctness.

## Schedule work across devices

Give a paired controller a job and a list of eligible computers. Keep one enrollment responsible for the result even if the controller restarts.

### Plan the work

Use the [controller setup](FACTORY_OPERATIONS.md#schedule-across-devices) and verified profiles. This example uses `edge` and `server`. Run the simulation offline, then check the steps using the selected profile.

```sh
python3 -B -m examples.factory.pool simulate
USELESS_OS_PROFILE=edge python3 -B -m examples.factory.pool compose sandbox observability --isolation container
```

### Enqueue once

Use fresh job and project names. The agent requests a container and gives the scheduler two choices. Each device still checks its own permissions and available resources.

```sh
printf '%s\n' '{"python":"print(6*7)","expect":"42","isolation":"container"}' |
  python3 -B -m examples.factory.pool enqueue calc-once --project totals --profiles edge server
```

For a repeatable offline calculation only, the paired controller also accepts `--failover-after 120` at enqueue. Review the [duplicate execution rules](FACTORY_MATURITY.md#move-repeatable-work) first. The original device may still finish. After reassignment check `previous_owners` for outstanding cleanup.

### Collect the result

Drain the queue or run `tick` periodically. The journal saves the owner before submission. Read the job on that profile using `factory.status`. Project history contains summaries and locally recorded decisions.

```sh
python3 -B -m examples.factory.pool drain --wait 120
python3 -B -m examples.factory.pool history totals
```

> Check that the default example kept one owner, the output is `42`, verification passed and cleanup is clear. Queue estimates assume serial execution.

> Stop on `unknown` and let the controller poll the original owner. Never submit a second copy, relax isolation or authorize another device to clear the queue.

## Promote and roll back a worker

Put a verified Python worker into service for on-demand sandbox calls. Keep the previously healthy worker available for rollback.

### Check the target

Use a [preapproved delivery target](FACTORY_OPERATIONS.md#bind-a-delivery-target) and a [signed change](#inspect-the-signed-patch) containing only `worker.py`. Confirm the destination supports the exact route. The example assumes a target called `totals` on the `server` profile.

```sh
USELESS_OS_PROFILE=server python3 -B -m examples.factory.onboard delivery --isolation container
python3 -B -m examples.factory.release totals status
```

### Promote the checked bytes

Set `JOB` and `DIGEST` from the verified source job. The controller checks the signature and target policy. It starts a fresh sandbox at the destination for the health input. Only a match and clear cleanup can change the active selection.

```sh
python3 -B -m examples.factory.release totals promote --job "${JOB:?Set JOB}" --digest "${DIGEST:?Set DIGEST}"
```

### Call and monitor the worker

Give the agent an example that matches this worker. Use `check` for a health probe. A confirmed failure triggers a check of the previous worker. Use `rollback` to explicitly restore a previously healthy selection after rechecking it.

```sh
printf '%s\n' '{"input":"50 -8","expect":"42"}' |
  python3 -B -m examples.factory.release totals invoke
python3 -B -m examples.factory.release totals check
```

> Check the active digest, the returned job names, `healthy` and the actual output. Each invocation uses a fresh sandbox.

> Stop on missing evidence, unexpected identity or uncertain cleanup. Inspect the named job before deciding what to do next. No persistent daemon is installed.

## Add a reviewer role

Let an external agent define a reviewer with a skill file and give it a task. The reviewer uses the calling agent’s existing permissions.

### Ask what the computer needs

From a [paired client](AGENT_SETUP.md#request-a-workspace), check `GET /a2c/tools` and send this JSON to `POST /a2c`. Use the same named credential throughout. The response asks for a skill file or a repository. For executable code, use an [approved worker](SOFTWARE_FACTORY.md#build-a-repository-worker).

```json
{"type":"ACTION","seq":1,"session_id":"roles","tool_call_id":"ask-1","tool":"factory.plan","args":{}}
```

### Plan a reviewed skill

From the paired checkout, plan the [sample reviewer](../examples/factory/reviewer.md) or supply your own reviewed skill file. Use a fresh name matching its frontmatter. Planning leaves the role uninstalled. Check that the intended reasoning model is configured and allowed to receive the task.

```sh
python3 -B -m examples.factory.role reviewer examples/factory/reviewer.md
```

### Delegate a concrete question

With permission to register the role and use the configured model, send one task on stdin. This command repeats the plan, requires `ready` and installs the same instructions for this caller. It checks the `factory.run` handoff and sends one A2A `SendMessage` on the same device. No console is needed.

```sh
printf '%s\n' 'A sales worker ignores refunds. What test catches this for 50 and -8?' |
  python3 -B -m examples.factory.role reviewer examples/factory/reviewer.md --install-and-run
```

An installed role persists. If the response is lost, check `factory.list` and A2A `ListTasks` before retrying. For additional questions use [the existing role](SOFTWARE_FACTORY.md#define-a-role). Use `factory.remove` only when authorized to retire it.

> Check the completed task for a useful answer covering refunds. A reasoning model needs enough context for the skills and task. The [local trial](#delegate-a-fix-to-a-local-model) accepts `--role` to test this handoff with a larger context. Check any claimed file change by reading the file back.

> Stop if the role asks for extra privileges or a different credential. A role grants no new tools. A required pipeline reviewer is a [separate specialist setting](FACTORY_WORKFLOWS.md#connect-specialists).

## Turn an issue into a draft

Select an open GitHub issue, verify the proposed fix and choose whether to send it for review. An agent can finish the verification without publishing anything.

### Validate locally first

Run the GitHub client tests and the [local repair example](#repair-a-refund-bug) from the checkout. The Rust test exercises a simulated GitHub API. It checks the base branch, executable files, deletions and repeated requests.

```sh
python3 -B -m unittest discover -s tests -p 'test_factory.py'
cargo test --locked github_creates_one_draft
```

### Read one live issue

The paired agent needs GitHub CLI issue read access and a GitHub-backed pipeline with a builder. Run preflight first. The bundled `refunds` example uses a local archive and cannot read GitHub issues.

```sh
python3 -B examples/factory/submit.py --preflight
```

Set `PIPELINE` to the requested pipeline with an approved `github` source and empty `issue_blockers`. Set `ISSUE` to the selected open issue number or its GitHub URL. The pipeline determines which repository to read. Issue text is untrusted and may reach configured models.

```sh
python3 -B -m examples.factory.issue "${PIPELINE:?Set PIPELINE}" "${ISSUE:?Set ISSUE}"
```

On HTTP 404 check the issue number, repository and `gh auth status`. Stop if the issue is missing or inaccessible. Never invent a replacement.

The command without `--draft` reads the issue, requests verification and returns a job name and patch digest. Review the patch with `--artifact patch`. Reusing the same issue content and pipeline selects the same job.

### Publish only with authorization

This live command can create a branch and draft pull request and trigger repository automation. Require a [review destination](FACTORY_WORKFLOWS.md#publish-for-review), `draft_eligible: true`, a separate device credential and prior authority to publish. If the issue or pipeline changes, it can start a new verification. To publish only a previously reviewed digest, use [explicit digest publication](FACTORY_WORKFLOWS.md#publish-for-review).

```sh
python3 -B -m examples.factory.issue "${PIPELINE:?Set PIPELINE}" "${ISSUE:?Set ISSUE}" --draft
```

> Check the publication receipt and the draft’s base branch. Merging and production deployment stay outside the workflow.

> Stop on an unexpected repository, moved base or uncertain publication. Inspect GitHub before retrying. The local tests create no public history.

## Turn an alert into a proposal

Send a short incident report from a trusted monitor. The factory can diagnose the problem and verify a proposed change while keeping publication disabled.

### Limit incident intake

Check the selected pipeline first. If setup is needed, an authorized maintainer can configure an approved [pipeline and specialists](FACTORY_WORKFLOWS.md#connect-specialists) with a planner, builder and `events: [alert]` under `spec`. Use a paired monitoring identity. Confirm that `alert` appears for the selected pipeline.

```sh
python3 -B examples/factory/submit.py --discover
```

### Forward one sanitized alert

Authenticate and filter the original event in your monitoring system. Keep credentials, raw logs and customer details out of the signal. The adapter reads one JSON object per line. It opens no listener.

```sh
printf '%s\n' '{"id":"sales-27","event":"alert","signal":"Refunds increase the reported total."}' |
  python3 -B -m examples.factory.events refunds
```

### Follow the incident

Set `JOB` to the returned name. Redelivering the same event and ID selects that job. Use a fresh ID for a different incident.

```sh
python3 -B examples/factory/submit.py "${JOB:?Set JOB}" --resume
```

> Check the plan, independent verification and cleanup. Inspect the proposed files with `--artifact files` when verification passes.

> Stop if the event is disabled or the same ID carries different content. Incident jobs cannot publish. A separate authorized change is required for review.

## Inspect the signed patch

Find out what changed, which worker ran and how much of the dependency inventory the device could read.

### Read the original report

Use the same enrollment that completed [the refund repair](#repair-a-refund-bug). For another job, replace `fix-refunds` throughout. Verify that the job completed, the independent checks passed and the sandbox was removed.

```sh
python3 -B examples/factory/submit.py fix-refunds --resume
```

### Review every changed path

Read the diff and the final file map. A deleted path has a null value. A rename appears as deletion plus new content. Confirm the expected scope and executable modes before approving a patch.

```sh
python3 -B examples/factory/submit.py fix-refunds --artifact patch
python3 -B examples/factory/submit.py fix-refunds --artifact files
```

### Compare the evidence

The service verifies the stored artifact before returning it. A paired agent can also check the signature, job and all four parts offline. Set `FACTORY_PUBLIC_KEY` to a previously trusted hex public key obtained independently. Build the verifier once with prepared Cargo dependencies. See [the evidence format](FACTORY_WORKFLOWS.md#inspect-signed-evidence).

```sh
python3 -B examples/factory/submit.py fix-refunds --artifact manifest
python3 -B examples/factory/submit.py fix-refunds --artifact sbom
cargo build --locked --offline --example verify_factory
python3 -B examples/factory/submit.py fix-refunds --evidence |
  target/debug/examples/verify_factory fix-refunds "${FACTORY_PUBLIC_KEY:?Set trusted key}"
```

> Check `worker_sha256` against the CycloneDX metadata component. Review `dependency_count` and `inventory_partial` before relying on the declared dependencies.

> Stop on any mismatch or unknown signing key. A partial inventory can omit packages. The worker fingerprint alone cannot prove the build is reproducible.

## Recover an interrupted job

Reconnect after a lost session or explicitly recheck a saved candidate after a service restart. Keep the original job identity and remaining budget.

### Enable recovery before submission

The agent reads `factory.discover` for `resumable`. If setup is needed for future jobs, a maintainer can configure recovery under `spec` in the device’s [pipeline definition](FACTORY_WORKFLOWS.md#prepare-a-pipeline). This opts in to temporarily storing the request and candidate in private job state. Enable `factory.resume` for the intended caller. The default leaves recovery off.

```yaml
  resumable: true
```

### Read before retrying

Use the same paired caller and job name. A client disconnect usually leaves work running. This command only reads status. With a zero wait it can return exit code two while work is still active.

```sh
python3 -B examples/factory/submit.py fix-refunds --resume --wait 0
```

### Recheck a saved candidate

Only proceed for `interrupted` with `resumable: true`. Recovery clears the old sandbox and checks the source and saved change in fresh environments. It keeps the deadline, agent calls and current attempt. It can run the remaining review and repair steps.

```sh
python3 -B examples/factory/submit.py fix-refunds --recover
```

> Check `resume_count`, verification and cleanup. A job allows at most two explicit recoveries. No publication is replayed.

> Stop if the policy, pipeline, source or runtime changed. If recovery is unavailable, use `factory.cancel` for pending cleanup. Cleanup discards a saved candidate. Inspect the original work before submitting a new job.

## Export factory metrics

Read aggregate measurements without exporting the job inputs, source, outputs or caller names. Each paired agent sees its own recent work.

### Check access

Ask `factory.onboard` for the metrics task. Use the intended profile. This read works without a connected sandbox or a telemetry collector.

```sh
python3 -B -m examples.factory.onboard metrics
```

### Extract a snapshot

Compare `objectives_accepted` with `objectives_finished`. The estimate `cost_per_accepted_change_micros` includes priced model calls from failed objectives in the same window. An unpriced call or zero accepted changes leaves the estimate unavailable. Never substitute zero. Compare [sandbox performance](SANDBOX_JOBS.md#compare-recent-jobs) with the sample counts on each runtime gauge.

Call `factory.metrics` without arguments. Store the JSON only in an approved location. The sample time is in Unix milliseconds. Each caller window contains at most 32 recent jobs and 32 recent operations.

```sh
python3 -B -m examples.factory.metrics
```

### Connect a dashboard

For Prometheus, use the device HTTPS origin with the path `/a2c/metrics` and an authorized bearer from a credential file. A collector holding that token has the token’s full permissions. For a collector that should never hold a token, have the paired agent supply a textfile snapshot instead.

```sh
python3 -B -m examples.factory.metrics --format prometheus --output useless_metrics.prom
```

> Check the window sizes, queue and execution p95, verified jobs with clear cleanup and operations waiting for capacity. These values are gauges. Missing latency or cost means there was no measurement.

> Stop if identity, permission or freshness is uncertain. A failed scrape must never be reported as zero failures. Keep credentials out of labels and logs.

## Check service targets

Ask an agent to measure a rolling window of factory gauges. Find persistent problems and tell when there is too little data to decide.

### Choose thresholds

Check the original profile through [metrics discovery](#export-factory-metrics). Save this example as `targets.json`. It requires no paused canaries in the last three sampled minutes and at least nine out of ten queue readings at or below two seconds.

```json
{
  "releases_paused": {"max": 0, "minutes": 3, "passPercent": 100},
  "queue_p95_ms": {"max": 2000, "minutes": 10, "passPercent": 90}
}
```

### Collect one sample each minute

Use the same verified `USELESS_OS_PROFILE` for each poll. Schedule the paired client once per minute. It records aggregate numbers locally, replaces repeated samples within a minute and retains up to one day. An idle queue can have no measurable latency.

```sh
python3 -B -m examples.factory.health sample --targets targets.json
```

### Read the trend

Read the latest window without submitting work. Compare first, last, peak and change. Export fixed numeric series to a private Prometheus textfile. Include unknown status and the timestamp in alerts. See [window semantics](FACTORY_MATURITY.md#measure-service-targets).

```sh
python3 -B -m examples.factory.health show --targets targets.json
python3 -B -m examples.factory.health show --targets targets.json --format prometheus --output targets.prom
```

> Check that every target has a complete fresh window. Exit 0 means met, 1 reports a breach, 2 means insufficient or stale data and 3 means collection or configuration failed.

> Stop any automated promotion that requires a passing target if samples are missing, stale or over the limit. Investigate with the original caller before changing the threshold.

## Follow a job across stages

Check job progress, cleanup and runtime history with the original caller. Optionally export selected lifecycle data to a collector you control.

### Inspect the device

The submitting agent can find a job with `factory.jobs`. Use its name to read a status snapshot without prompts, source, worker output or raw errors. Poll with a delay while work is active. Compare attempts, stage durations, verification, export state and cleanup.

```sh
python3 -B examples/factory/submit.py "${JOB:?Set JOB}" --summary
```

Check `language` and `test_only`. A tests-only project skips installation and worker execution. A fresh sandbox can retry provisioning once before execution. Read `provision_retries` separately from workflow attempts. A retained session is intentionally open. Confirm `cleanup=clear` after final use. Never retry cleanup on an active session.

To compare runtimes without starting work, use `factory.jobs` and read `analytics.runtimes`. The paired client can extract these numbers without names or outputs.

```sh
python3 -B examples/factory/submit.py --runtime-history
```

Each caller sees up to 32 recent jobs. Compare the sample count, mean and p95 of `execution_ms` per timed job and `cpu_usec` and `memory_peak_bytes` per measured disposable sandbox. Session reuse and missing private counters yield no resource sample. A single backend provides no ranking.

For a nonempty window, `analytics` reports verified jobs with clear cleanup, p95 queue and execution times, failures by stage, recoveries and known costs. Read [the metric definitions](FACTORY_OPERATIONS.md#observe-and-validate) before comparing devices.

Each `factory.jobs` summary includes `attention`. Read `inspect_job` with the original caller, confirm `check_cleanup` and consider `review_recovery` before discarding a saved change. For `export_queued`, allow the telemetry retry. For `check_export`, inspect the collector and configuration. Never replay a verified job to repair an export.

An authorized local agent can inspect the whole queue with `useless do factory.monitor`. The [operator console](GUIDE.md#monitor-the-factory) shows this view. A maintainer can set `costPerCallMicros` under `spec` for a flat USD estimate per agent call. The collector trial below is optional.

### Start a local collector

For a disposable trial, set `COLLECTOR_IMAGE` to a reviewed, preloaded OpenTelemetry Collector image with the debug exporter. Run from the checkout as a supervised foreground process. The [sample configuration](../examples/factory/collector.yaml) prints signal counts.

```sh
docker run --rm --pull=never -p 127.0.0.1:14318:4318 \
  -v "$PWD/examples/factory/collector.yaml:/etc/otelcol/config.yaml:ro" \
  "${COLLECTOR_IMAGE:?Set COLLECTOR_IMAGE}"
```

### Send a verified job

While the collector runs, prepare [the local model trial](#delegate-a-fix-to-a-local-model) and run it with the collector. Stop the temporary collector afterwards. For a persistent service use [telemetry settings](FACTORY_WORKFLOWS.md#export-telemetry) and set `extended` to true for metrics and traces.

```sh
python3 -B scripts/model_smoke.py --model "$MODEL" --image useless-worker:local \
  --collector http://127.0.0.1:14318
```

> Check the original job’s status, verification and cleanup. For comparisons report samples, mean and p95 by runtime. For an authorized collector trial check logs, metrics and spans. The service reports `exported` after all configured signals succeed.

> Stop on missing authority. Treat missing counters as unknown and compare similar workloads only. A partial or failed export leaves the local job result intact. Never resubmit a job to repair telemetry.

## Check sandbox isolation

Run two disposable workers and check for non-root execution, inherited state and a visible daemon socket. Choose the runtime that your machine actually provides.

### Prepare the engine

On a prepared device with `inline_python` enabled, the paired agent can run both jobs through A2C. This requires no host or engine access. Record the two job names and skip the maintainer trials below.

```sh
python3 -B -m examples.factory.isolation
```

For an optional maintainer trial use the small image from [the local repair example](#repair-a-refund-bug). The [isolation check](../scripts/isolation_smoke.py) enables inline Python only inside a temporary device. It places a marker in the first worker’s temporary directory and checks for a clean second run.

```sh
cargo build --locked
python3 -B scripts/isolation_smoke.py --backend docker --image useless-worker:local
```

### Test another backend when available

Check the route before submitting any job. An agent can request `container`, `gateway`, `gvisor` or `microvm` and must keep that requirement in the job. Record results in the [validation tracker](VALIDATION.md).

```sh
python3 -B -m examples.factory.onboard isolation --isolation microvm
```

For [gVisor](OPENSHELL.md#gvisor), select `gvisor` on a device with runsc registered. For [Kata](OPENSHELL.md#kata-microvms), use an eligible host with the runtime registered. For [OpenShell](OPENSHELL.md#prepare-the-device), supply your authenticated gateway name and an image available there. Run only the command for your configured backend.

```sh
python3 -B scripts/isolation_smoke.py --backend kata --image useless-worker:local
```

```sh
python3 -B scripts/isolation_smoke.py --backend openshell \
  --gateway openshell --image useless-worker:local
```

### Interpret the results

Docker, gVisor and Kata runs also check for active non-loopback interfaces and IPv4 routes. The OpenShell adapter uses the configured gateway policy. Validate that policy separately. The Docker check has run locally. Live Kata and OpenShell checks remain pending.

> Check for two clean non-root runs, no visible Docker socket and clear cleanup. The maintainer trial also checks an environment sentinel.

> Stop on any unexpected access or unavailable backend. Keep native fallback disabled. These checks cover specific properties and provide no tenant isolation guarantee.

## Create an application from a requirement

Ask for an inventory counter, a title page, a deduplicating worker or a scheduled sum. A provisioning agent can prepare a matching project and tests under a preapproved rule. For custom features use a pinned repository with a builder or supplied edits.

### Match the approved requirement

On the device, a provisioning agent uses an [intake rule](FACTORY_APPLICATIONS.md#approve-intake) for the named application. The example assumes the testing program named `inventory` and a device-approved local source. A paired caller can skip this step for an existing program.

```sh
printf '%s' '{"objective":"Build an inventory counter API","environment":"testing"}' |
  python3 -B -m examples.factory.provision inventory --home "${DEVICE_HOME:?Set DEVICE_HOME}"
```

### Preview the work

As the paired caller, check the environment and boundary. The client supplies the matching starter implementation and the device runs independent tests. A preview submits no work.

```sh
printf '%s' '{"objective":"Build an inventory counter API","environment":"testing","isolation":"container","starter":true,"deploy":true}' |
  python3 -B -m examples.factory.application plan inventory
```

### Submit the approved request

Use the returned program digest as `PROGRAM_PIN`. Request delivery only if authorized. A resident agent can send the matching file proposal in `factory.objective` and follow `factory.progress`. Use the same caller to [start the service](#run-a-stateful-service) after successful delivery.

```sh
python3 -B -c 'import json,os; print(json.dumps(dict(objective="Build an inventory counter API",environment="testing",isolation="container",starter=True,deploy=True,name="inventory-first",program_sha256=os.environ["PROGRAM_PIN"])))' |
  python3 -B -m examples.factory.application create inventory --wait 300
```

> Check for completed work, successful tests, signed changes and clear cleanup. Inspect the release before starting the application.

> Stop if the request does not fit the approved contract or if the environment, digest or isolation changed. Never invent a new approval.

## Preview and cancel an objective

Inspect the work, cost estimate and affected applications before dispatch. An authorized caller can stop an unfinished objective and its children.

### Ask for a plan

Send the proposed objective to `factory.negotiate` with the approved program as target. The result lists workflow steps, dependencies, consumers and resource estimates. Supply any required files before dispatch.

```sh
printf '%s' '{"goal":"Correct negative refunds","isolation":"container","constraints":{"memory_mib":512,"max_cost_micros":2000000}}' |
  python3 -B -m examples.factory.program plan refunds
```

### Wait for an event

After [submitting the approved operation](#run-a-factory-program), use its original name. The authenticated request waits up to twenty seconds. A pending event keeps the operation alive. Reconnect to the same name for the next event.

```sh
python3 -B -m examples.factory.program watch refund-check --wait 20
```

### Cancel only on instruction

For cancellation send `factory.cancel` with the objective name and text `objective`. The device requests cleanup and blocks pending publication. A completed release needs its own [checked rollback](#check-and-advance-a-release).

```sh
python3 -B -m examples.factory.program cancel refund-check --wait 30
```

> Check for terminal status cancelled, clear child cleanup and an unchanged release. An accepted cancellation request can still be pending.

> Stop on an unpriced request with a cost ceiling, a changed plan or an unknown result. Read the original operation before deciding what to do next.

## Choose a service database

Use SQLite on a local device or a team database running PostgreSQL or MySQL. The service contract stays the same for callers.

### Select a storage profile

The provisioning agent installs a [private database profile](FACTORY_APPLICATIONS.md#choose-storage) and references it in the approved service. Omit storage for SQLite. This example configures a testing namespace on PostgreSQL.

```json
{"storage":{"backend":"postgresql","profile":"team","namespace":"inventory-test"}}
```

### Confirm the selected backend

A resident agent calls `factory.negotiate` for the program. Inspect `service.storage` and `storage_ready`. A connection check cannot prove write access. Use the first authorized service operation to check the transaction.

```sh
python3 -B -m examples.factory.onboard storage --program inventory --isolation container
```

### Verify a saved record

After [starting the service](#run-a-stateful-service), send a permitted write once and read the record back with a fresh operation name. An authorized provisioning agent can run the same disposable service exercise against both database engines using a local worker image.

```sh
python3 -B scripts/database_smoke.py --image "${IMAGE:?Set IMAGE}"
```

> Check the expected backend, restored values and a single update after a repeated operation. Verify a signed backup and its restore drill before moving data.

> Stop when the profile is unavailable. Never supply database credentials in a prompt, worker input or agent call. Changing profiles does not copy records.

## Move a verified application

Transfer signed changes between two devices that already approve the same source and workflow. A provisioning agent controls the transfer, and the destination repeats verification.

### Export a checked release

Use the source device's local operator scope. The package can include private code and records. Choose a new private output path. Include a slot only after [checking the signed backup](#verify-a-service-backup).

```sh
useless --home "${SOURCE_HOME:?Set SOURCE_HOME}" application export inventory inventory.package --slot 1
```

### Check the destination

Transfer the package through an authorized private channel. Verify the sender key and package digest independently. The target needs a matching approved program, an empty release and an unused state slot with restore permission.

```sh
umask 077
useless --home "${TARGET_HOME:?Set TARGET_HOME}" application import inventory inventory.package \
  --trust "${SENDER_KEY:?Set SENDER_KEY}" --sha256 "${PACKAGE_DIGEST:?Set PACKAGE_DIGEST}" --slot 2 > handoff.json
```

### Repeat the acceptance checks

Submit the returned proposal on the target with `factory.objective` in the same local scope. Delivery requires separate authorization. Check the new evidence before using `service-restore` with the returned slot and digest on a stopped service. Start it and verify a known record. The [local two-device exercise](../scripts/agent_smoke.py) uses disposable homes.

```sh
python3 -B scripts/agent_smoke.py --image "${IMAGE:?Set IMAGE}"
```

> Check the signature, program and source identities, independent tests, stopped restore and confirmed readback.

> Stop on any mismatch. A package cannot grant execution authority, carry database credentials or replace target policy.

## Check a proposed fix privately

The `private-check` task checks an approved fix against cases that stay on the verifier. Supply only `verification`, `version` and `isolation`, normally `container`. Preflight alone also accepts `headroom` set to true.

### Check readiness

```sh
python3 -B -m examples.factory.onboard private-check < reference.json
```

```text
do factory.onboard private-check {"verification":"change-17","version":"v3","isolation":"container"}
```

### Submit and reconnect

```sh
python3 -B examples/factory/submit.py refund-check-17 < reference.json
python3 -B examples/factory/submit.py refund-check-17 --verification-resume < reference.json
```

```text
do factory.submit refund-check-17 {"verification":"change-17","version":"v3","isolation":"container"}
do factory.status refund-check-17 {"verification":"change-17","version":"v3","isolation":"container"}
```

A queued or running job is pending. After a restart read the original name with the original reference. `verification_unavailable` means the reference is absent, changed or not granted to this caller. Ask the operator for access.

A check may use `gvisor` or `microvm` only when `factory.discover` lists that route under `verification.isolations` and `private-check` readiness confirms the same backend. Otherwise stop. Each new job name spends one attempt from the shared budget. After a failed check, `factory.status` with text `feedback` returns one coarse category when the operator consented. `exhausted_attempts` has no next step. An `unstable` stability leaves the outcome uncertain.

To verify a finished private check, send `factory.status` for the job with `{"receipt":{"version":"v3","base":"<40 hex>","head":"<40 hex>"}}`. The device checks the stored receipt against a public key the operator pinned for this caller. The response has exactly `job`, `version`, `base`, `head`, `outcome` and `cleanup`. `outcome` is `pass`, `fail` for a signed failure, `inconclusive`, `invalid` or `unavailable`. Only `pass` with `cleanup` `clear` succeeds. A missing pin or a changed definition gives `unavailable`. A stale revision, wrong issuer, renamed job or altered receipt gives `invalid`. Missing cleanup never passes. The receipt cannot be published, installed or read as a signed code change. Paired clients pipe `{"version":"v3","base":"<40 hex>","head":"<40 hex>"}` to `python3 -B examples/factory/submit.py JOB --receipt`.

> Check the original name, `request_matches` on reconnect, completed status, `verified` true and clear cleanup.

> Stop on a refusal, a blocker or uncertain cleanup. Never submit again under a new name or publish a check result.

## Draft and review a private check

The `check-draft` task. An approved draft reference and a role as author, reviewer or builder.

An author proposes cases with `seconds` and either `cases` or `fixture` true. The author or builder calls `request-review`. A separate reviewer sends `decide` with the returned `binding` and `decision` approve or reject. The builder sees only the draft reference, state, editing time and rejection count. `withdraw` removes the approved check. Post-failure exceptions stay with the operator monitor and never change a verdict.

Read ops: `status`. Write ops: `propose`, `request-review`, `decide`, `withdraw`. A lost reply is read back with op `resume` under the same operation name. `uncertain` means the effect is unconfirmed, so repeat only the identical request. Reusing an operation name with different input fails with `operation_conflict`. `workflow_unavailable` means the record is absent or this caller has no role. Ask the operator.

```sh
python3 -B -m examples.factory.native ready check-draft sample
python3 -B -m examples.factory.native write check-draft sample --operation sample-1 --op request-review
python3 -B -m examples.factory.native resume check-draft sample --operation sample-1
```

```text
do factory.onboard check-draft {"ref":"sample"}
do factory.objective sample-1 {"workflow":"check-draft","ref":"sample","op":"request-review"}
do factory.progress sample-1 {"workflow":"check-draft","ref":"sample","op":"resume"}
```

> Check that the state is `approved` before running the check.

> Stop on `self_approval`, `stale_review` or `withdrawn`. Never review your own draft.

## Check a private pull request

The `pr-check` task. An approved project reference and a pull request number.

Every op takes only `number`. The default read `plan` is a dry run with no effects. `check` stages the approved archives and submits one check for the current base and head. `status` shows `pending` until the job ends, then the pinned receipt outcome. `report` records an advisory on the recording transport only, moving from pending to at most one final result. A changed base or head needs a new check. Live reporting stays unavailable.

Read ops: `plan`, `status`. Write ops: `check`, `report`. A lost reply is read back with op `resume` under the same operation name. `uncertain` means the effect is unconfirmed, so repeat only the identical request. Reusing an operation name with different input fails with `operation_conflict`. `workflow_unavailable` means the record is absent or this caller has no role. Ask the operator.

```sh
python3 -B -m examples.factory.native ready pr-check sample
echo '{"number":4}' | python3 -B -m examples.factory.native read pr-check sample --operation sample-1 --op plan --input
python3 -B -m examples.factory.native resume pr-check sample --operation sample-1
```

```text
do factory.onboard pr-check {"ref":"sample"}
do factory.progress sample-1 {"workflow":"pr-check","ref":"sample","op":"plan","input":{"number":4}}
do factory.progress sample-1 {"workflow":"pr-check","ref":"sample","op":"resume"}
```

> Check that `base` and `head` match the intended change and that only a `pass` outcome is treated as verified.

> Stop on `stale_revision`, `stale_metadata`, `contradictory_remote`, `receipt_invalid` or `receipt_unavailable`.

## Propose an objective from an issue

The `issue-proposal` task. An approved project reference, an issue number and its exact revision.

`propose` takes `number` and `revision` and records one bounded, non-deploying objective that passed the program simulation. Issue text is treated as data. `status` takes the returned `objective` key. The proposal starts no worker. While `check_needed` is true, the returned `request` can be sent to `factory.objective` under that key as a separate decision.

Read ops: `status`. Write ops: `propose`. A lost reply is read back with op `resume` under the same operation name. `uncertain` means the effect is unconfirmed, so repeat only the identical request. Reusing an operation name with different input fails with `operation_conflict`. `workflow_unavailable` means the record is absent or this caller has no role. Ask the operator.

```sh
python3 -B -m examples.factory.native ready issue-proposal sample
echo '{"number":7,"revision":"2026-01-01T00:00:00Z"}' | python3 -B -m examples.factory.native write issue-proposal sample --operation sample-1 --op propose --input
python3 -B -m examples.factory.native resume issue-proposal sample --operation sample-1
```

```text
do factory.onboard issue-proposal {"ref":"sample"}
do factory.objective sample-1 {"workflow":"issue-proposal","ref":"sample","op":"propose","input":{"number":7,"revision":"2026-01-01T00:00:00Z"}}
do factory.progress sample-1 {"workflow":"issue-proposal","ref":"sample","op":"resume"}
```

> Check that the same issue revision returns the same `objective` key and that `deploy` and `publish` are false.

> Stop on `issue_rejected`, `stale_revision`, `objective_binding_changed` or `objective_blocked`.

## Propose a dependency fix

The `dependency-proposal` task. An approved scan reference and one blocking finding ID.

`propose` takes one `finding` and records a single approved dependency change. `recheck` takes the returned `candidate_sha256` and reads the independent rescan and acceptance stored for this reference. `review_only` is the strongest state. Nothing is released or activated.

Read ops: `status`. Write ops: `propose`, `recheck`. A lost reply is read back with op `resume` under the same operation name. `uncertain` means the effect is unconfirmed, so repeat only the identical request. Reusing an operation name with different input fails with `operation_conflict`. `workflow_unavailable` means the record is absent or this caller has no role. Ask the operator.

```sh
python3 -B -m examples.factory.native ready dependency-proposal sample
echo '{"finding":"ADV-1"}' | python3 -B -m examples.factory.native write dependency-proposal sample --operation sample-1 --op propose --input
python3 -B -m examples.factory.native resume dependency-proposal sample --operation sample-1
```

```text
do factory.onboard dependency-proposal {"ref":"sample"}
do factory.objective sample-1 {"workflow":"dependency-proposal","ref":"sample","op":"propose","input":{"finding":"ADV-1"}}
do factory.progress sample-1 {"workflow":"dependency-proposal","ref":"sample","op":"resume"}
```

> Check that `updates` holds one change and `release` is false.

> Stop on `stale_scan`, `untrusted_scan`, `unrelated_change`, `stale_rescan`, `untrusted_rescan` or `new_blocking_finding`.

## Explain review eligibility

The `review-eligibility` task. An approved eligibility reference, an existing objective of this caller and the full head revision.

`status` takes `objective` and `revision`. The device evaluates stored CI, reviewer, path and receipt evidence. The strongest decision is `ready_for_review`, which only means a human reviewer can look. `merge_authority` and `deploy_authority` are always false. This decision is separate from the advisory check.

Read ops: `status`. Write ops: none. This task is read-only. Repeat the same request after a disconnect. `workflow_unavailable` means the record is absent or this caller has no role. Ask the operator.

```sh
python3 -B -m examples.factory.native ready review-eligibility sample
echo '{"objective":"sample-objective","revision":"cccccccccccccccccccccccccccccccccccccccc"}' | python3 -B -m examples.factory.native read review-eligibility sample --operation sample-1 --op status --input
```

```text
do factory.onboard review-eligibility {"ref":"sample"}
do factory.progress sample-1 {"workflow":"review-eligibility","ref":"sample","op":"status","input":{"objective":"sample-objective","revision":"cccccccccccccccccccccccccccccccccccccccc"}}
```

> Check that `decision` is `ready_for_review` or `not_ready` and that `writes` is 0.

> Stop on any `not_ready` reason and follow the returned `next` step.

## Run a blinded study

The `study` task. An approved study reference, a caller-chosen study ID and one role as author, replayer or scorer.

Every op takes `study`. The author calls `blind` and then `freeze` with `cases`, and sees only ticket IDs and text. The replayer calls `replay` with `digest` and reads `replay-status`. Only the fixed synthetic refund control runs; other replays stay unrun. The scorer calls `score` with `digest` and receives aggregates. `field_validation` is always false and a historical study stays pending.

Read ops: `status`, `replay-status`. Write ops: `blind`, `freeze`, `replay`, `score`. A lost reply is read back with op `resume` under the same operation name. `uncertain` means the effect is unconfirmed, so repeat only the identical request. Reusing an operation name with different input fails with `operation_conflict`. `workflow_unavailable` means the record is absent or this caller has no role. Ask the operator.

```sh
python3 -B -m examples.factory.native ready study sample
echo '{"study":"s1"}' | python3 -B -m examples.factory.native write study sample --operation sample-1 --op blind --input
python3 -B -m examples.factory.native resume study sample --operation sample-1
```

```text
do factory.onboard study {"ref":"sample"}
do factory.objective sample-1 {"workflow":"study","ref":"sample","op":"blind","input":{"study":"s1"}}
do factory.progress sample-1 {"workflow":"study","ref":"sample","op":"resume"}
```

> Check that declined, unknown and unrun counts remain in the score.

> Stop on `digest_conflict`, `missing_arm`, `study_changed`, `study_owned` or `labels_required`.

## Compare recorded results and costs

The `comparison` task. An approved comparison reference and one of reviewer, agents or pilot.

Choose `reviewer`, `agents` or `pilot` with no input. The device scores the stored records once and returns `sample`, `denominator`, `uncertainty` and aggregate counts. Identifiers are removed and a missing cost stays null. No result enables a model or overrides a failed check.

Read ops: `reviewer`, `agents`, `pilot`. Write ops: none. This task is read-only. Repeat the same request after a disconnect. `workflow_unavailable` means the record is absent or this caller has no role. Ask the operator.

```sh
python3 -B -m examples.factory.native ready comparison sample
python3 -B -m examples.factory.native read comparison sample --operation sample-1 --op reviewer
```

```text
do factory.onboard comparison {"ref":"sample"}
do factory.progress sample-1 {"workflow":"comparison","ref":"sample","op":"reviewer"}
```

> Check that `enables_model` and `overrides_checks` are false.

> Stop on `comparison_unavailable` or `invalid_comparison`.

## Inspect stored host evidence

The `host-evidence` task. An approved host evidence reference.

`status` reads a stored run and image inventory. An inspector sees `evidence` as `simulated`, `format_validated`, `observed` or `blocked`, with `missing` evidence and the next owner step. A regular caller sees only `ready`. Nothing on the host is probed or changed.

Read ops: `status`. Write ops: none. This task is read-only. Repeat the same request after a disconnect. `workflow_unavailable` means the record is absent or this caller has no role. Ask the operator.

```sh
python3 -B -m examples.factory.native ready host-evidence sample
python3 -B -m examples.factory.native read host-evidence sample --operation sample-1 --op status
```

```text
do factory.onboard host-evidence {"ref":"sample"}
do factory.progress sample-1 {"workflow":"host-evidence","ref":"sample","op":"status"}
```

> Check that only `observed` evidence is ready.

> Stop when `missing` lists evidence and pass that list to the owner.

## Rehearse a rollout

The `rollout-rehearsal` task. An approved rehearsal reference, the expected generation and the merged revision and archive digest.

`status` reports review eligibility, observed merge, merged bytes, revision verification, rollout authorization, health and rollback target as separate states. `rehearse` takes `generation`, `revision` and `archive_sha256` and starts a simulated canary in disposable state. `observe` takes the rehearsal `generation` and applies the stored sample. The live release is never changed.

Read ops: `status`. Write ops: `rehearse`, `observe`. A lost reply is read back with op `resume` under the same operation name. `uncertain` means the effect is unconfirmed, so repeat only the identical request. Reusing an operation name with different input fails with `operation_conflict`. `workflow_unavailable` means the record is absent or this caller has no role. Ask the operator.

```sh
python3 -B -m examples.factory.native ready rollout-rehearsal sample
echo '{"generation":"base","revision":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","archive_sha256":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"}' | python3 -B -m examples.factory.native write rollout-rehearsal sample --operation sample-1 --op rehearse --input
python3 -B -m examples.factory.native resume rollout-rehearsal sample --operation sample-1
```

```text
do factory.onboard rollout-rehearsal {"ref":"sample"}
do factory.objective sample-1 {"workflow":"rollout-rehearsal","ref":"sample","op":"rehearse","input":{"generation":"base","revision":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","archive_sha256":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"}}
do factory.progress sample-1 {"workflow":"rollout-rehearsal","ref":"sample","op":"resume"}
```

> Check that `rehearsal.simulated` is true and `external_effects` is 0.

> Stop on `release_changed`, `content_changed`, `sample_required` or any `blocked_` reason.

## Rehearse recovery end to end

The `recovery-rehearsal` task. An approved recovery rehearsal reference.

`run` drives the scripted repair, refused premature release, observed merge, unhealthy canary, rollback and incident readback in a disposable folder. Every stage is marked simulated. Owner actions are listed and never performed by the agent.

Read ops: `status`. Write ops: `run`. A lost reply is read back with op `resume` under the same operation name. `uncertain` means the effect is unconfirmed, so repeat only the identical request. Reusing an operation name with different input fails with `operation_conflict`. `workflow_unavailable` means the record is absent or this caller has no role. Ask the operator.

```sh
python3 -B -m examples.factory.native ready recovery-rehearsal sample
python3 -B -m examples.factory.native write recovery-rehearsal sample --operation sample-1 --op run
python3 -B -m examples.factory.native resume recovery-rehearsal sample --operation sample-1
```

```text
do factory.onboard recovery-rehearsal {"ref":"sample"}
do factory.objective sample-1 {"workflow":"recovery-rehearsal","ref":"sample","op":"run"}
do factory.progress sample-1 {"workflow":"recovery-rehearsal","ref":"sample","op":"resume"}
```

> Check that `simulated` is true and `live_releases` is 0.

> Stop on `invalid_scenario` or `role_required`.

## Rehearse a verifier restore

The `restore-rehearsal` task. An approved restore rehearsal reference.

`run` builds a disposable synthetic home, backs it up with the signing key held by a separate custodian and restores it into a new folder. It checks the signer against an independent pin, the ledger, permissions and revoked access. Pending work is listed and never reissued. The request accepts no home path and leaves the real home unchanged.

Read ops: `status`. Write ops: `run`. A lost reply is read back with op `resume` under the same operation name. `uncertain` means the effect is unconfirmed, so repeat only the identical request. Reusing an operation name with different input fails with `operation_conflict`. `workflow_unavailable` means the record is absent or this caller has no role. Ask the operator.

```sh
python3 -B -m examples.factory.native ready restore-rehearsal sample
python3 -B -m examples.factory.native write restore-rehearsal sample --operation sample-1 --op run
python3 -B -m examples.factory.native resume restore-rehearsal sample --operation sample-1
```

```text
do factory.onboard restore-rehearsal {"ref":"sample"}
do factory.objective sample-1 {"workflow":"restore-rehearsal","ref":"sample","op":"run"}
do factory.progress sample-1 {"workflow":"restore-rehearsal","ref":"sample","op":"resume"}
```

> Check that `state` is `restored`, `signer_preserved` is true and `reissued` is 0.

> Stop if `state` is `refused`. Report `refusal` to the operator. A physical restore drill is an owner action.

## Report device continuity

The `device-continuity` task. An approved device continuity reference.

`capacity` compares measured headroom with the exact approved verification profile and returns the approved `request`. `edge` summarizes the saved edge exercise and reports `architecture`, `restart`, `cleanup`, `signature_readback` and `evidence_source` separately. Unmeasured values are `unknown`. Neither op starts work, reboots, flashes, provisions, changes networking or moves a job.

Read ops: `capacity`, `edge`. Write ops: none. This task is read-only. Repeat the same request after a disconnect. `workflow_unavailable` means the record is absent or this caller has no role. Ask the operator.

```sh
python3 -B -m examples.factory.native ready device-continuity sample
python3 -B -m examples.factory.native read device-continuity sample --operation sample-1 --op capacity
```

```text
do factory.onboard device-continuity {"ref":"sample"}
do factory.progress sample-1 {"workflow":"device-continuity","ref":"sample","op":"capacity"}
```

> Check that `request` and `profile` match the approved verification and that `blocked` is empty.

> Stop if `blocked` is not empty or a value is `unknown`. The physical drill stays with the owner.

## Review a rendered infrastructure plan

The `infra-review` task. An approved infrastructure review reference.

`review` compares the pinned baseline and candidate rendered plans with the pinned manifest as data. It returns `decision`, `write_authority` false, `changes`, `unresolved`, bounded `reasons` under opaque resource aliases and the next reviewer action. Identical plans give `unchanged`. A capacity increase inside the manifest limits gives `within_manifest`. An unapproved removal gives `blocked` with `unexpected_removal`. Duplicate resources, unsupported formats and ambiguous ownership give `refused`. A favorable review cannot authorize any change.

Read ops: `review`. Write ops: none. This task is read-only. Repeat the same request after a disconnect. `workflow_unavailable` means the record is absent or this caller has no role. Ask the operator.

```sh
python3 -B -m examples.factory.native ready infra-review sample
python3 -B -m examples.factory.native read infra-review sample --operation sample-1 --op review
```

```text
do factory.onboard infra-review {"ref":"sample"}
do factory.progress sample-1 {"workflow":"infra-review","ref":"sample","op":"review"}
```

> Check that `write_authority` is false and `effects` is 0, then pass `decision` to the reviewer.

> Stop if `decision` is `refused` or `blocked`. Never apply a plan from this result.
