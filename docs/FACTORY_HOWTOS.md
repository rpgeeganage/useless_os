# Software factory how-tos

**Experimental on main.** These examples run from the Useless OS checkout. A paired client uses a private `USELESS_OS_TOKEN_FILE` and an HTTPS or loopback `USELESS_OS_URL`. A direct `useless do` command runs on the device in the operator’s scope. Keep the same enrollment throughout a job.

- [Connect a runtime](#connect-a-runtime) or [add a reviewer](#add-a-reviewer-role).
- Start with [sandbox code](#run-code-in-a-sandbox), [building a project](#build-a-project-offline) or [repairing a bug](#repair-a-refund-bug).
- Try [a local model](#delegate-a-fix-to-a-local-model), [GitHub review](#turn-an-issue-into-a-draft) or [incident intake](#turn-an-alert-into-a-proposal).
- Verify [the evidence](#inspect-the-signed-patch), [interrupted work](#recover-an-interrupted-job), [observability](#follow-a-job-across-stages) and [isolation](#check-sandbox-isolation).

## Run code in a sandbox

Give the computer a short program and the answer you expect. The device creates a fresh sandbox, runs the code and removes the environment.

### Check the device

The maintainer needs a [prepared runtime](OPENSHELL.md#prepare-the-device), permission for `sandbox.run` and explicit `inline_python` opt-in. Use Talk or A2A for a resident request. Send this as one turn.

```text
do sandbox.status
```

Look for `connected`, `jobs_eligible` and `inline_python`. The last two must be true. No model is needed for an explicit tool request.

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

### Check the answer

Starting with a goal instead of code? With a model and `generate_python` enabled, [ask for an implementation](SOFTWARE_FACTORY.md#ask-for-an-implementation) using `factory.solve`, tests and expected output.

For a resident request, ask for the report in a new turn. For the paired client, read its final JSON. Use a new name if you change the program.

```text
do factory.status answer-demo
```

> Check for `completed`, output `42`, `verified: true` and `cleanup: clear`.

> Stop if the runtime is unavailable or inline code is disabled. Ask for an approved project build or check [runtime settings](OPENSHELL.md#enable-jobs-and-monitoring).

## Connect a runtime

Pick where the agent’s code will run. Use the same job API on a small Debian board, a development container or a larger server.

### Inspect device capacity

Run these commands on the device with the intended state directory. Check the hardware tier, available slots and limiting reasons. [Feature settings](FEATURES.md#reduce-optional-features) can reduce work further. A remote gateway can keep the build off a small machine.

```sh
useless do capacity.read
useless do factory.discover
```

### Configure one engine

A maintainer chooses [local Docker](OPENSHELL.md#local-docker), an [OpenShell gateway](OPENSHELL.md#openshell-gateway) or [Kata](OPENSHELL.md#kata-microvms). For OpenShell, install the CLI, authenticate the gateway, confirm a compute driver and prepare the worker image on its engine. Retire active environments before changing an existing profile.

Put this example in `factory/runtime.json` under the device state directory. Replace the gateway, preloaded image and approved source with your own. This profile keeps inline Python off. The device handles gateway operations for the caller.

```json
{"backend":"openshell","gateway":"openshell","image":"useless-worker:local","repositories":["local:refunds"]}
```

### Confirm the connection

Ask the device for a live probe. In the console, open Factory and choose Check runtime. A maintainer can [link a runtime dashboard](GUIDE.md#connect-dashboards) in `factory/interfaces.json` when a separate web interface exists.

```sh
useless do sandbox.status
```

> Check the selected backend, `status: connected` and `jobs_eligible: true`. Run the [sandbox checks](#check-sandbox-isolation) before relying on a new machine.

> Stop on a missing engine, unavailable compute driver or disabled feature. The device never switches to a host shell. Physical Pi validation remains pending.

## Build a project offline

Run a Python, Make, Rust, Go or Node.js project against a known input. The agent supplies a source and task. The device selects the build commands.

### Prepare the tools

On a development machine with Cargo, Git, Python and a local Docker engine, build the optional larger image. Image preparation can download packages. The jobs themselves run offline. Use the same [engine socket](OPENSHELL.md#local-docker) as the service.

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

On a paired device, use a [staged source](OPENSHELL.md#public-and-local-sources) allowed by the operator. This example assumes the same archive layout as the test. Set `REVISION` to the full pinned revision and use a fresh job name. The client reads the backend from the device.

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

Use a checkout with Cargo, Git, curl, Python and [local Docker](OPENSHELL.md#local-docker). Build the small worker image on the service engine. The test uses temporary device state, a local bare Git destination and scripted loopback agents.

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

## Delegate a fix to a local model

Let a planner explain the bug, a builder edit the worker and a reviewer assess the proposed change. Try the whole exchange with a synthetic issue.

### Prepare local inference

Use the small Docker worker image from [the refund example](#repair-a-refund-bug), a local `llama-server` executable and a compatible instruction model in GGUF format. Set `MODEL` to the local file. The test starts its own loopback processes.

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

On a persistent device, [configure each role](FACTORY_WORKFLOWS.md#connect-specialists) and its credentials outside the checkout. A named specialist receives the task and allowed source. A model endpoint used by the resident remote driver must accept JSON object mode. Try this resident turn with the configured pipeline.

```text
do factory.execute model-refunds {"pipeline":"refunds","goal":"Include negative refunds in the sales total."}
```

> Check the plan, implementation, private checks, review and signature in the job history. The local trial reports attempts, agent calls and cleanup.

> Stop on `invalid_agent_response` or `agent_budget_exhausted`. Inspect role settings and response formats. A model’s answer still needs independent checks.

## Add a reviewer role

Let an external agent define a reviewer with a skill file and give it a task. The reviewer uses the calling agent’s existing permissions.

### Ask what the computer needs

From a [paired client](AGENT_SETUP.md#request-a-workspace), check `GET /a2c/tools` and send this JSON to `POST /a2c`. Use the same named credential throughout. The response asks for a skill file or a repository. For executable code, use an [approved worker](SOFTWARE_FACTORY.md#build-a-repository-worker).

```json
{"type":"ACTION","seq":1,"session_id":"roles","tool_call_id":"ask-1","tool":"factory.plan","args":{}}
```

### Register a reviewed skill

Run this example in the checkout with your device token file configured. The name must match the skill’s frontmatter. This registers instructions for your enrollment only. It stops if the name already exists.

```sh
python3 -B - <<'PY'
import json, os
from pathlib import Path
from examples.factory.submit import Device
url = os.getenv("USELESS_OS_URL", "http://127.0.0.1:8787")
device = Device(url, Path(os.environ["USELESS_OS_TOKEN_FILE"]).read_text().strip())
skill = "---\nname: reviewer\ndescription: Inspect a change.\n---\nCheck for missing tests."
args = {"target": "reviewer", "text": json.dumps({"skill": skill})}
if device.call("factory.plan", **args)["status"] != "ready":
    raise SystemExit("Check approval and existing registrations")
print(device.call("factory.install", **args)["status"])
PY
```

### Delegate a concrete question

After `installed`, send this request to `POST /a2a`. Use a fresh `messageId` for each distinct task. Alternatively, `factory.run` prepares the role message and returns `delegation_required`. Send that message through A2A to start inference.

```json
{"jsonrpc":"2.0","id":1,"method":"SendMessage","params":{"message":{"messageId":"review-1","role":"ROLE_USER","metadata":{"useless":{"agent":"reviewer"}},"parts":[{"text":"Which tests are missing if a sales total only counts positive amounts?"}]}}}
```

> Check the completed task for a useful answer covering refunds. A reasoning model is needed for analysis. Check any claimed file change by reading the file back.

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

For the live steps, replace `OWNER/REPO#123` with a real open issue in the public repository approved by your pipeline. Configure the [review destination](FACTORY_WORKFLOWS.md#publish-for-review) before submitting. The paired client needs `gh` with issue read access. The device needs a builder. Issue text is untrusted and may reach configured models.

```sh
python3 -B -m examples.factory.issue refunds 'OWNER/REPO#123'
```

The default command reads the issue, requests verification and returns a job name and patch digest. Review the patch with `--artifact patch`. Reusing the same issue content and pipeline selects the same job.

### Publish only with authorization

This live command can create a branch and draft pull request and trigger repository automation. Run it only on an approved destination with an authorized enrollment and a separate device credential. If the issue or pipeline changes, it can start a new verification. To publish only a previously reviewed digest, use [explicit digest publication](FACTORY_WORKFLOWS.md#publish-for-review).

```sh
python3 -B -m examples.factory.issue refunds 'OWNER/REPO#123' --draft
```

> Check the publication receipt and the draft’s base branch. Merging and production deployment stay outside the workflow.

> Stop on an unexpected repository, moved base or uncertain publication. Inspect GitHub before retrying. The local tests create no public history.

## Turn an alert into a proposal

Send a short incident report from a trusted monitor. The factory can diagnose the problem and verify a proposed change while keeping publication disabled.

### Limit incident intake

Configure an approved [pipeline and specialists](FACTORY_WORKFLOWS.md#connect-specialists) with a planner, builder and `events: [alert]` under `spec`. Use a paired monitoring identity. Confirm that `alert` appears for the selected pipeline.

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

The service verifies the stored artifact before returning it. For independent verification, pin the device public key separately, verify the Ed25519 signature over the exact payload bytes and compare the patch digest with `artifact_sha256`. See [the evidence format](FACTORY_WORKFLOWS.md#inspect-signed-evidence).

```sh
python3 -B examples/factory/submit.py fix-refunds --artifact manifest
python3 -B examples/factory/submit.py fix-refunds --artifact sbom
```

> Check `worker_sha256` against the CycloneDX metadata component. Review `dependency_count` and `inventory_partial` before relying on the declared dependencies.

> Stop on any mismatch or unknown signing key. A partial inventory can omit packages. The worker fingerprint alone cannot prove the build is reproducible.

## Recover an interrupted job

Reconnect after a lost session or explicitly recheck a saved candidate after a service restart. Keep the original job identity and remaining budget.

### Enable recovery before submission

Under `spec` in the device’s [pipeline definition](FACTORY_WORKFLOWS.md#prepare-a-pipeline), opt in to temporarily storing the request and candidate in private job state. Enable `factory.resume` for the intended caller. The default leaves recovery off.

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

## Follow a job across stages

See where a job spent time, which checks failed and whether cleanup finished. Export selected lifecycle data to a collector you control.

### Inspect the device

Open Factory in the [operator console](GUIDE.md#monitor-the-factory) or run the device command below. Select a job to inspect attempts, stage timings, agent calls and cleanup. A maintainer can set `costPerCallMicros` under `spec` to estimate USD cost per agent call. This is a flat estimate independent of token usage.

```sh
useless do factory.monitor
```

### Start a local collector

For a disposable trial, set `COLLECTOR_IMAGE` to a reviewed, preloaded OpenTelemetry Collector image with the debug exporter. Run from the checkout and keep the terminal open. The [sample configuration](../examples/factory/collector.yaml) prints signal counts.

```sh
docker run --rm --pull=never -p 127.0.0.1:14318:4318 \
  -v "$PWD/examples/factory/collector.yaml:/etc/otelcol/config.yaml:ro" \
  "${COLLECTOR_IMAGE:?Set COLLECTOR_IMAGE}"
```

### Send a verified job

In another terminal, prepare [the local model trial](#delegate-a-fix-to-a-local-model) and run it with the collector. Stop the collector with Ctrl+C afterwards. For a persistent service use [telemetry settings](FACTORY_WORKFLOWS.md#export-telemetry) and set `extended` to true for metrics and traces.

```sh
python3 -B scripts/model_smoke.py --model "$MODEL" --image useless-worker:local \
  --collector http://127.0.0.1:14318
```

> Check for logs, metrics and spans at the collector. The service reports `exported` after all configured signals succeed.

> Stop and inspect `telemetry_pending` if exports build up. The web service retries transient failures. A partial or failed export leaves the local job result intact.

## Check sandbox isolation

Run two disposable workers and check for non-root execution, inherited state and a visible daemon socket. Choose the runtime that your machine actually provides.

### Prepare the engine

Use the small image from [the local repair example](#repair-a-refund-bug). The [isolation check](../scripts/isolation_smoke.py) enables inline Python only inside a temporary device. It places a marker in the first worker’s temporary directory and checks for a clean second run.

```sh
cargo build --locked
python3 -B scripts/isolation_smoke.py --backend docker --image useless-worker:local
```

### Test another backend when available

For [Kata](OPENSHELL.md#kata-microvms), use an eligible host with the runtime registered. For [OpenShell](OPENSHELL.md#prepare-the-device), supply your authenticated gateway name and an image available there. Run only the command for your configured backend.

```sh
python3 -B scripts/isolation_smoke.py --backend kata --image useless-worker:local
```

```sh
python3 -B scripts/isolation_smoke.py --backend openshell \
  --gateway openshell --image useless-worker:local
```

### Interpret the results

Docker and Kata runs also check for active non-loopback interfaces and IPv4 routes. The OpenShell adapter uses the configured gateway policy. Validate that policy separately. The Docker check has run locally. Live Kata and OpenShell checks remain pending.

> Check for two clean non-root runs, an absent environment sentinel, no visible Docker socket and clear cleanup.

> Stop on any unexpected access or unavailable backend. Keep native fallback disabled. These checks cover specific properties and provide no tenant isolation guarantee.
