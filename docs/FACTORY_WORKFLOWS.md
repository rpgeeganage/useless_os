# From a regression to a verified patch

[Agent software factory](SOFTWARE_FACTORY.md) · [Runtime setup](OPENSHELL.md#prepare-the-device) · [Feature flags](FEATURES.md) · [Client skill](../skills/software-factory/SKILL.md)

**Experimental on main.** Give a resident or external agent a goal, a proposed change or an incident. The device owns the approved sources, verification steps, private examples and retry limits. The agent can disconnect, check progress and collect the signed change. Publication requires its own authorization. Production rollout remains outside the workflow.

## Try the refund example

The [sample worker](../examples/factory/refunds/worker.py) sums positive sales. Its project test passes. A sale of 50 and a refund of 8 should total 42. The original worker returns 50 and the first scripted fix returns 58. A separate acceptance run catches both mistakes.

From a checkout with Cargo, Git, Python 3, curl and a prepared [local engine](OPENSHELL.md#local-docker), run the [smoke test](../scripts/workflow_smoke.py). Use the name of a preloaded, reviewed image on that engine.

```sh
cargo build --locked
python3 -B scripts/workflow_smoke.py --backend docker --image useless-worker:local
```

This creates a temporary device, Git repository and bare destination. It checks a two-file fix, tampered evidence, a scoped branch, an incident with a failed first attempt and a successful repair, plus access from two enrolled clients. The A2A specialists and OTLP collector are scripted loopback fixtures. The sandbox and Git operations are real. No public repository, model account or monitoring service is needed.

## Call the device

Use the intended enrollment for every step. Check `GET /a2c/tools`, then `factory.discover` and `sandbox.status`. Require a listed pipeline, no unmet requirements, a connected engine and positive job capacity. Check `editable`, `builder`, `max_attempts`, `max_agent_calls` and `timeout_seconds`. A listed builder still needs a working model or specialist. No endpoint credentials, private cases or expected answers appear in discovery.

The [reference client](../examples/factory/submit.py) expects `USELESS_OS_TOKEN_FILE` to point to a private file containing the enrolled token. `USELESS_OS_URL` defaults to `http://127.0.0.1:8787`. Use HTTPS or a loopback tunnel. For the sample pipeline below, an external agent can supply the implementation itself.

```sh
python3 -B examples/factory/submit.py --discover
python3 -B examples/factory/submit.py fix-refunds --wait 0 <<'JSON'
{"pipeline":"refunds","goal":"Count sales and refunds.","files":{"worker.py":"from amounts import total\nimport sys\nif __name__ == '__main__':\n    print(total(map(int, sys.stdin.read().split())))\n","amounts.py":"def total(items):\n    return sum(items)\n"}}
JSON
python3 -B examples/factory/submit.py fix-refunds --resume
python3 -B examples/factory/submit.py fix-refunds --artifact patch
python3 -B examples/factory/submit.py fix-refunds --artifact manifest
```

With a [builder](#connect-specialists) configured, omit `files`. The resident request is `do factory.execute repair-refunds {"pipeline":"refunds","goal":"Count sales and refunds."}`. The equivalent external request goes to `POST /a2c`.

```json
{"type":"ACTION","seq":1,"session_id":"repair","tool_call_id":"submit-1","tool":"factory.execute","args":{"target":"repair-refunds","text":"{\"pipeline\":\"refunds\",\"goal\":\"Count sales and refunds.\"}"}}
```

Poll `factory.status` with the same target and a fresh call ID. Service submissions generally return `queued`. Direct CLI submissions wait. Reusing a job name with identical input retrieves the same report. Changed input needs a new name. Require `completed`, `verified: true`, `verification: passed` and `cleanup: clear`. Read `factory.artifacts` with the job name and one of `manifest`, `files`, `patch` or `sbom` as plain text. Check the actual diff. For failures see [recovery](SOFTWARE_FACTORY.md#accept-or-recover-the-result).

## Prepare a pipeline

A maintainer installs the reviewed policy and skills, provisions a [runtime](OPENSHELL.md#prepare-the-device) and approves the source. Keep the files below under the device state directory, outside caller workspaces. Restrict credential files to the service account. Protect pipeline files as operator configuration. Version them privately if they contain acceptance cases. Never load a pipeline definition from the submitted project.

1. Select a backend and preloaded image in `factory/runtime.json`. For example, use `{"backend":"docker","image":"useless-worker:local","repositories":["local:refunds"]}`. Prepare Python 3 even for a Make project. Include all build tools and dependencies in the reviewed image. Prefer immutable image identifiers.
2. Stage a trusted [Git archive](OPENSHELL.md#public-and-local-sources) of the example with `worker.py` and `test_worker.py` directly below its single prefix, under `factory/sources/refunds/<revision>.tar.gz`. Bind it to the actual revision in your source repository. A public GitHub project can use an approved HTTPS URL and a full revision instead.
3. Install [the sample definition](../examples/factory/factory.yaml) at `factory/pipelines/refunds/factory.yaml`. Replace the revision placeholder with the full lowercase 40-character Git revision, keep the quotes and match the runtime backend. Set `source.subdir` when using a project inside a larger archive.

```yaml
apiVersion: useless.os/v1alpha1
kind: SoftwareFactory
spec:
  source:
    repo: local:refunds
    revision: "<full lowercase revision>"
    backend: docker
    build: python
  editable: [worker.py, amounts.py]
  context: [test_worker.py]
  reproduce: true
  holdouts:
    - input: "50 -8"
      expect: "42"
    - input: "-7 -3"
      expect: "-10"
  maxAttempts: 2
  maxAgentCalls: 4
  timeoutSeconds: 600
```

The public sample illustrates the mechanism. Use independent, unpublished cases on your device. This example accepts proposed files without a model. For unattended retries, add a builder. The [signed policy](POLICY.md) must permit the selected action, `factory.execute`, `factory.artifacts`, `factory.status`, `factory.build`, `factory.test`, `factory.run`, `sandbox.create` and `sandbox.remove`. Also enable discovery, runtime checks and cancellation for the caller. The [feature settings](FEATURES.md) can further restrict the available tools.

## What runs and what gets checked

1. The supervisor snapshots the approved source once, records its SHA-256 and opens a clean sandbox to inspect the declared inputs. `reproduce: true` requires a successful baseline build and at least one wrong answer. A crash or build failure is reported separately. The supervisor removes this sandbox before requesting changes.
2. The planner can diagnose a task. The builder receives allowed source text, the goal or signal and any plan. A caller-supplied `files` map replaces the first builder call. Keys must be exact `editable` paths relative to the project root. Values are complete UTF-8 replacements or new files. Deletions, shell commands in YAML and arbitrary paths are unsupported.
3. A fresh sandbox reconstructs the candidate from the pinned archive. It runs the [Python or Make build and tests](OPENSHELL.md#worker-contract). Optional `checks: [ruff, mypy, pytest, bandit, gitleaks]` run in order, each in its own fresh sandbox reconstructed from the pinned source and changes. A missing tool or nonzero exit blocks acceptance. Use `pinnedFiles` to map read-only inputs, such as a lockfile, to lowercase SHA-256 digests. A mismatch stops the workflow. These checks cover specified bytes and the installed tools. They cannot establish dependency safety or prevent a malicious project from misleading its own tests.
4. The service discards the test workspace and rebuilds from the original bytes and proposed files in another sandbox. The worker receives each private input through stdin. The service compares stdout with the expected text after removing trailing CR and LF from stdout. Expected values stay on the service. Use non-secret test inputs. A worker can observe its input. Hidden cases are never added to builder prompts or raw failure messages.
5. An optional reviewer must return approval. Failed checks, worker execution, holdouts or review may trigger another builder attempt. The builder receives its previous proposal and a failure category. Once the limits are reached the job stops. Other failures such as a changed workflow or an unavailable endpoint stop immediately. On success the device signs the evidence and retains the result.

| Setting | Limits |
| --- | --- |
| Definition and inputs | 64 KiB YAML. Up to 24 paths across `editable`, `context` and `pinnedFiles`. No hidden path components. Selected source files up to 16 KiB each, combined inspection JSON up to 32 KiB. |
| Archive and changes | Up to 24 MiB compressed, 64 MiB extracted and 10,000 entries. No symbolic links or special files. Request text up to 16 KiB. Generated file map up to 24 KiB. |
| Cases | 1–12 private input and expected output pairs, 8 KiB per field. Goal or signal up to 4 KiB. |
| `maxAttempts` | 1–3, default 1, including the initial proposal |
| `maxAgentCalls` | 1–8, default 4, shared by planner, builder, retries and reviewer |
| `timeoutSeconds` | 5–1800, default 600. Checked between stages and cases. An in-flight command and cleanup can finish after the budget. Queue time is separate. |

## Connect specialists

Add role assignments under `spec`. Each role is optional for supplied changes. Use `resident` for the configured local or remote model, or a named A2A endpoint. Configuring these roles authorizes workflow model calls independently of inline Python generation. The signed policy must allow `mind.ask` and the `factory-generation` feature must remain eligible.

```yaml
  agents:
    planner: resident
    builder: implementation
    reviewer: review
  events: [alert, test_failure, github_issue]
```

For `implementation` place `{"url":"https://agent.example.org/a2a","authenticated":true}` in `factory/agents/implementation.json`. Store the bearer token alone in `factory/agents/implementation.token`. Repeat for each named role. Use trusted specialists only. They receive source text and task data, including incident details. The builder and reviewer may see proposed files. Avoid secrets in selected files, signals and prompts.

External endpoints require curl, signed `net.fetch` and an allowed hostname. Only HTTPS or loopback HTTP is accepted. No embedded credentials, redirects, query or fragment. The device sends a synchronous A2A JSON-RPC `SendMessage` request. Within 60 seconds return a matching ID and a completed task with JSON text in the first artifact’s first part. Role responses are `{"plan":"diagnosis and plan"}`, `{"files":{"worker.py":"complete text"}}` or `{"approve":true}`. Incomplete tasks, malformed replies and refusals block progression.

## Trigger a repair from monitoring

Connect a trusted monitor or webhook receiver that authenticates the upstream event, selects the relevant incident and strips secrets. Explicitly enable event names and both planner and builder. Pass a stable upstream ID, an event type and a short sanitized signal to the [line-oriented adapter](../examples/factory/events.py). It uses the same named device token as the client. Run it from the checkout.

```sh
printf '%s\n' '{"id":"sales-27","event":"alert","signal":"Refunds increase the reported total."}' | python3 -B -m examples.factory.events refunds
```

The adapter supplies `factory.event` with the fixed pipeline, event and signal. It returns the job name for follow-up. Redelivery with the same ID and event uses the same name. Changed content under that name conflicts. Review failed submissions before retrying. No public listener or automatic log forwarding is installed. Even a verified incident job **cannot publish**. Start a separately authorized change if the fix should enter review.

## Inspect signed evidence

The first verified change creates `factory/provenance.key`. Protect and back up this private signing key. Its loss prevents reading previously signed records through the verification API. The manifest includes the exact UTF-8 `payload` string, an Ed25519 signature and a public key, both hex-encoded. Independent consumers should pin the device public key out of band, verify the exact payload bytes, then compare the SHA-256 of the patch. The returned key alone cannot establish the signer’s identity.

The signed payload binds the job scope, source, workflow, runtime settings, policy, steps, attempt and digests of the patch, changed files and SBOM. The [CycloneDX file inventory](https://cyclonedx.org/docs/1.6/json/) covers changed source files only. There is no inventory of all transitive dependencies or container layers. The signed deliverable is the change set. Ordinary worker runs return job reports. [Device state](STATE.md#software-factory) retains the evidence beyond sandbox removal.

## Publish for review

Publication is optional. Configure one destination under `spec` before starting a `factory.execute` job. Grant `factory.publish` only as needed. Authorize exact device scopes, either `operator` or `caller-` followed by the enrollment ID from the device’s installation scope. A display name is insufficient. A caller can only publish its own verified job. Use the direct CLI as operator or an explicitly listed named enrollment over A2C. Unnamed A2C callers and the resident model cannot publish.

```yaml
  publish:
    git: /srv/repos/refunds.git
    branch: main
    callers: [operator]
```

For a local archive select a trusted bare Git repository corresponding to that exact snapshot. For approved public GitHub sources replace `git` with `github: owner/repo` matching the source. Use a simple base branch name. Install `gh` on the service path, allow `api.github.com` and `codeload.github.com` under `net.fetch`, and restrict `factory/github.token` to the service. Use a repository-scoped token with only the permissions needed to write contents and open pull requests. Review repository automation first. Creating a branch or draft PR can trigger external workflows.

After checking the patch use `factory.publish` with the job name and **the exact patch digest** as text, or `python3 -B examples/factory/submit.py fix-refunds --publish "$PATCH_SHA256"` as an authorized enrollment. Publication verifies the evidence and current configuration, checks the pinned base, then creates a separate branch or [draft GitHub pull request](https://docs.github.com/en/rest/pulls/pulls). Repeated successful requests return the receipt. A changed base or conflicting branch blocks new publication. Recheck remote state after an interrupted request. There is no automatic merge, force push or production deployment.

## Export telemetry

Optionally place `{"url":"https://collector.example.org/v1/logs","authenticated":true}` in `factory/telemetry.json` and a bearer token in `factory/telemetry.token`. The same endpoint restrictions apply. A finished execution attempts one [OTLP/HTTP JSON](https://opentelemetry.io/docs/specs/otlp/) log export with an opaque correlation ID, lifecycle fields, durations and available artifact, workflow and policy digests. No caller name, job name, code, signal, prompt, output or raw error is exported. Keep digests private if they identify sensitive work.

Inspect `telemetry` in the report or console. Values include `exported`, `partial`, `failed` and `disabled`. Export is best effort with a three-second request timeout. Delivery failure leaves the local result intact. Queue rejections and interruptions may have no export. This is operational telemetry, separate from the device audit history.
