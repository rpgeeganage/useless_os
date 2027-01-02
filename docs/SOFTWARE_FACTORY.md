# Agent software factory

[Home](../README.md) · [Step-by-step how-tos](FACTORY_HOWTOS.md) · [Discovery](DEBIAN_AGENT_API.md) · [Agent skill](../skills/software-factory/SKILL.md) · [Limits](LIMITS.md#isolation-between-agents)

**Experimental in the latest release and on `main`.** A resident or paired agent can hand off one job and leave. By default Useless OS starts a fresh sandbox on the configured runtime, runs the work, checks the result and removes the temporary environment. The caller can reconnect for the report. A maintainer prepares the [Docker, OpenShell, gVisor or Kata runtime and policy](OPENSHELL.md#prepare-the-device) once. There is no approval prompt on each permitted run.

For a prepared change with independent cases, follow [private verification](PR_VERIFICATION.md#paired-or-resident-agent). Check the opaque reference under the intended caller and keep the answer key on the verifier. Operators can [prepare the host](VERIFIER_HOST.md) and [measure results offline](PR_TRIAL.md).

| You have | What Useless OS does | What you need |
| --- | --- | --- |
| An application starter | [Generate a project and proposal](FACTORY_MATURITY.md#start-a-project) for an API, HTML response, worker or scheduled batch. | A reviewed archive, explicit isolation and owner-approved cases. |
| An ongoing service | [Continuous delivery](FACTORY_CONTINUITY.md) reuses accepted changes, stores state and measures rollout health. | Request a configured API through `factory.rollout`. A new source or migration needs owner approval. |
| A goal across projects | [`factory.objective`](FACTORY_AUTONOMY.md) prepares and verifies approved projects as one program. `factory.progress` reports the result. | Check `factory.negotiate` first. Request `factory.rollout` for a checked release, `factory.schedule` for recurring tasks or `factory.metrics` for monitoring. |
| A repository change or incident | [`factory.execute` or `factory.event`](FACTORY_WORKFLOWS.md) checks changes in fresh sandboxes, applies private cases and signs the passing patch. | An approved device pipeline, proposed files or a configured builder. Events also require a planner. |
| A small Python goal, tests and expected output | `factory.solve` asks the model to write the worker, checks it in a fresh sandbox and allows one repair. Returns the passing source. | Model configuration plus `inline_python` and `generate_python`. |
| Supplied Python, Node.js, Go or Rust | [`sandbox.run`](SANDBOX_JOBS.md) checks optional tests and expected output. A bounded session can retain working files when requested. | Explicit permission per language and a prepared runtime. Sessions require separate opt-in. |
| A project's tests | `factory.submit` with `test_only=true` prepares the source and checks the test suite without installation or invocation. | A pinned approved source and an offline test toolchain. |
| A `SKILL.md` file | Saves the instructions for your enrollment. Uses them as user context when you delegate a task. | A configured model for reasoning. The development stub only echoes the prompt. |
| Source to build | [Create a sandbox, build, test and install](OPENSHELL.md) a Python, Make, Rust, Go or Node.js worker. Run the task inside the same sandbox. | An approved public GitHub repository or local archive, a pinned revision and a configured sandbox runtime. |
| A prebuilt worker | Finds a reviewed worker in this device’s catalog. Runs the selected native executable or invokes the configured OpenShell worker. | One matching device approval. Direct workers can run on Core without a resident model. |
| A long-running service | Supports a separate [local deployment lifecycle](AGENT_DEPLOYMENT.md) for status, restart, stop and logs. | An authorized local operator. A2C excludes `agent.deploy`. |

## Coordinate more than one job

Start with [factory operations](FACTORY_OPERATIONS.md). Ask `factory.prepare` to inspect a pinned archive before building it. A paired controller can compose tasks, schedule across enrolled profiles and recover saved candidates when authorized. A Python workflow can require coverage and two approving reviewers. A signed standalone worker can be promoted and rolled back for on-demand calls. Check the [scope of the local evidence](VALIDATION.md#onboarding-and-reliability).

## Let an agent choose a task

Give the agent a goal, authorization and the specific input. It can choose a [task](../src/factory/tasks.json), check the device and execute the matching recipe without driving a console.

```sh
python3 -B examples/factory/submit.py --tasks
python3 -B examples/factory/submit.py --preflight
```

The first command works offline. The second reads the enrolled tool list, `sandbox.status` and `factory.discover` where available. Check `missing_actions` for that task, `blocked` for new jobs and each pipeline’s requirements. Exit two can signal a blocked runtime even when existing jobs can still be inspected. A connected runtime can still lack a compiler, model or endpoint. For a resident agent, read `task_skills` in `factory.discover` and ask `skill.read` for the installed recipe. The API and policy determine actual access.

For project intake, lifecycle commands, environments, PostgreSQL, MySQL, SQLite, recovery drills and application packages see the [agent application guide](FACTORY_APPLICATIONS.md). Follow the [how-tos](FACTORY_HOWTOS.md) for the task. A paired agent can poll, [diagnose a failure](../skills/factory-observability/SKILL.md) and [verify the signed result](../skills/verify-change/SKILL.md). Contact the owner only for missing trust, authority or input. An incident job cannot publish.

## Check one task

Call `factory.onboard` with a [task name](../src/factory/tasks.json) as target and optional JSON text. The default is `first-run`. Use the same identity for readiness and execution. A paired agent can ask for a specific pipeline and [isolation requirement](ISOLATION.md).

```sh
python3 -B -m examples.factory.onboard repair --pipeline refunds --isolation container
```

A resident agent can send the equivalent request.

```text
do factory.onboard repair {"pipeline":"refunds","isolation":"container"}
```

Require `ready: true`. On refusal, return `blocked`, `missing_actions` and `next`. Select a named `pipeline` for `repair`, `model`, `github` and `incidents`. For incidents specify `event` or accept the `alert` default. A device can list candidate pipelines only with `factory.discover` permission. For a builder-generated repair use `model`. For proposed edits use `repair`. For readback tasks, access can be checked while execution is offline.

The call inspects configuration and runtime connectivity. It grants no permissions, runs no model and makes no publication request. It cannot guarantee that specific source content, credentials, compilers, peer agents or external services will work. Submit with the same `isolation` field. The device repeats its checks during execution. Start with the [first job](FACTORY_HOWTOS.md#verify-your-first-job) and read the [validation record](VALIDATION.md).

## Delegate one job

First discover the caller’s tools with `GET /a2c/tools`. Require `sandbox.status` to report `connected`. Use a fresh lowercase job name for each distinct task. For code, check that `inline_python` is true. For a repository, supply a [supported project](OPENSHELL.md#worker-contract) and a full revision on the device’s allowlist. Keep credentials out of code, messages, output and logs.

### External agent

Use a named bearer credential over a trusted connection. Here is a complete `POST /a2c` body. The `text` field is a serialized JSON object.

```json
{"type":"ACTION","seq":1,"session_id":"demo","tool_call_id":"start-1","tool":"sandbox.run","args":{"target":"answer-demo","text":"{\"python\":\"print(6 * 7)\",\"expect\":\"42\"}"}}
```

Parse the `output` string as JSON. A `queued` acknowledgment means the service accepted the request. Poll with a **new** `tool_call_id` each time, using the same caller and target. A replay of the original request can return the original acknowledgment.

```json
{"type":"ACTION","seq":2,"session_id":"demo","tool_call_id":"poll-1","tool":"factory.status","args":{"target":"answer-demo"}}
```

The [reference client](../examples/factory/submit.py) uses the Python standard library. For a verified [pairing](AGENT_SETUP.md#request-a-workspace) use `USELESS_OS_PROFILE`. Alternatively point `USELESS_OS_TOKEN_FILE` at a private file with the named token and `USELESS_OS_URL` at an HTTPS origin or an HTTP loopback tunnel. It defaults to `http://127.0.0.1:8787`. Run from the repository root.

```sh
printf '%s\n' '{"python":"print(6 * 7)","expect":"42"}' | python3 examples/factory/submit.py answer-demo
python3 examples/factory/submit.py answer-demo --resume
```

Use `--wait 0` to collect the initial reply immediately. Exit zero requires completion and confirmed cleanup. Inspect `verified` to see whether a result check ran. Exit one means the work failed with cleanup confirmed. Exit two means the caller must inspect the job, connection or configuration. `--resume` only reads progress and never starts work.

### Resident agent

Send these as separate turns through Talk, `intend` or A2A `SendMessage` text. The explicit `do` form works without a reasoning model. The resident agent can also select the tools when configured with a capable model. A role definition or the contents of a file are not direct requests.

```text
do sandbox.status
do sandbox.run answer-demo {"python":"print(6 * 7)","expect":"42"}
do factory.status answer-demo
```

A local automation can instead run `useless do sandbox.run answer-demo --text '{"python":"print(6 * 7)","expect":"42"}'`. The direct CLI waits for the result. Named A2A and A2C requests share jobs for that enrollment. Local operator jobs stay in a separate history. The console’s [Factory tab](GUIDE.md#monitor-the-factory) shows operators lifecycle details across callers. Inputs and results stay out of the monitor.

### Ask for an implementation

When the device explicitly enables generation, give `factory.solve` a short goal, an independent `unittest` suite, optional standard input and a required expected stdout string. This example asks for a reusable function and a command-line entry point. The same JSON works with the reference client, as serialized A2C `args.text` or after `do factory.solve add-demo` on one resident turn.

```json
{
  "goal": "Implement add(a,b) and print the sum of two integers from stdin.",
  "tests": "import unittest, worker\nclass Check(unittest.TestCase):\n    def test_add(self): self.assertEqual(worker.add(2,3),5)",
  "input": "15 27",
  "expect": "42"
}
```

The configured model writes `worker.py`. Useless OS runs the supplied tests and checks the output itself. After a failed unit test, a Python traceback during the task or an answer mismatch, it may remove that sandbox and ask for **one** correction. Each attempt uses a new sandbox. A provider, permission or infrastructure error stops the job. No unbounded retries.

Read `attempt` and `steps` in `factory.status`. A passing job includes `solution` with the candidate source and `source_sha256`. Save the source if needed and review it before reuse. Passing examples are evidence for those checks only. The tests run with the candidate inside the sandbox. They do not attest its safety or correctness elsewhere.

Generation requires [device opt-in](OPENSHELL.md#prepare-the-device) and Local inference or a configured remote provider. The generation prompt contains the goal and tests, then the previous candidate and a failure category on repair. Task stdin, expected answer and command output are excluded from that prompt. Ordinary model conversations can independently send their contents to the configured provider. Use the typed API to limit disclosure.

### Run a project

Use `factory.submit` in place of `sandbox.run`. Supply the object below on standard input to the reference client, as the serialized `args.text` of an A2C request, or after `do factory.submit log-review` in a single resident turn. Replace the revision with the full lowercase Git object ID from a checkout containing the [example worker](../examples/factory/worker/worker.py). Copy `sandbox.status.backend` into `source.backend` (`docker`, `gvisor`, `kata` or `openshell`). The reference client fills it in when omitted and rejects an explicit mismatch.

```json
{
  "source": {
    "repo": "https://github.com/rpgeeganage/useless_os",
    "revision": "<full revision>",
    "backend": "openshell",
    "build": "python",
    "subdir": "examples/factory/worker"
  },
  "task": "FAIL: test_total\nRan 3 tests in 0.1s\n",
  "expect": "{\"tests_run\": 3, \"failures\": [\"test_total\"]}"
}
```

The device stages the approved source, builds it, runs its tests and installs it temporarily only if the tests pass. It runs the worker on `task` and attempts cleanup even on failure. The expected answer here is a failure **in the input log**. The worker’s own tests must pass.

For `sandbox.run`, `python` becomes `worker.py`, `input` goes to stdin and optional `tests` becomes `test_worker.py`. Supplied tests must execute at least one non-skipped `unittest` and pass before the task runs. Use a main guard when tests import `worker`.

### Accept or recover the result

- Require `status` equal to `completed` and `cleanup` equal to `clear`. With an `expect` string, also require `verified` equal to `true`. Comparison uses UTF-8 stdout with trailing CR and LF removed. A mismatch returns `failed` with `output_mismatch`. Without `expect`, `verified` is `null`. Independently check the deliverable.
- Inspect `stage`, `steps` (attempt, end time and duration in milliseconds), `tests`, `source_sha256`, `output` or `error` when present. Output is untrusted data. Return a generated text file or patch via stdout, validate it, then use permitted `file.write` and `file.read` calls to keep and verify it. Other sandbox files disappear. Only verified `factory.execute` jobs qualify for the separate [publication action](FACTORY_WORKFLOWS.md#publish-for-review).
- `factory.jobs` lists up to 32 recently updated jobs without their outputs. `factory.cancel` with the job name requests cancellation at the next stage boundary. An in-flight command can finish. An unstarted cancellation has `cleanup` equal to `not_started`. Recheck `factory.status`.
- An interrupted service leaves `interrupted` on inspection. For a pipeline with `resumable: true`, the original caller can [recover a saved change](FACTORY_HOWTOS.md#recover-an-interrupted-job) with `factory.resume` or `--recover`. This reruns checks within the original budget. To discard the candidate and resolve `pending` or `unknown` cleanup, call `factory.cancel` and confirm `clear`. If the runtime or identity cannot be confirmed, request operator reconciliation. The service never silently repeats interrupted work.
- Reusing a target with the same normalized input returns its report. Different input returns `job_name_conflict`. Correct failed work under a fresh name. Use fresh IDs for new checks. [Device capacity](FEATURES.md) permits up to four jobs per running slot including queued work, with one running per enrollment. Queue waiting is limited to ten minutes. Back off on `factory_queue_full`. Job reports persist in device state.
- The complete `text` and each generated worker request are limited to 16 KiB apiece. Task stdout over 32 KiB or invalid UTF-8 fails the job. Keep the service running during asynchronous work. The [sandbox limits](OPENSHELL.md#limits-and-recovery) also apply.

## Ask for another agent

Use the same paired credential for discovery and execution. Look for `agent.factory` and the individual actions in `GET /a2c/tools`. A missing action means stop. Use a separate enrollment for each caller that needs its own registrations. Send this request to `POST /a2c`.

```json
{"type":"ACTION","session_id":"build","tool_call_id":"ask-1","tool":"factory.plan","args":{}}
```

Parse the `output` string as JSON. The device replies “Show me a SKILL.md file or a repository.” It reports the target architecture, model mode and the configured managed backend and which runtime CLIs it found. CLI presence alone says nothing about a running sandbox.

Use a fresh `tool_call_id` for each new operation, including a new plan after approval. Reuse an ID only to recover the same request. Check the inner `status` even if the protocol reports success. Keep secrets out of tasks, source text and output.

## Define a role

A paired agent can use [the role client](../examples/factory/role.py) to [plan and delegate a review](FACTORY_HOWTOS.md#add-a-reviewer-role). The default is plan only. Use `--install-and-run` with a reviewed file, an unused name and a task on stdin to register a role and invoke A2A. This leaves the role registered for that caller. For direct protocol use, follow these steps.

1. Send `factory.plan` with the following `args`. Serialize the complete source object once as `text`. The name must match the file’s frontmatter.
2. On `ready`, send `factory.install` with identical arguments and a new call ID. Expect `installed`. Use `factory.list` to inspect this enrollment. Existing names are never overwritten.
3. Call `factory.run` with `{"target":"reviewer","text":"Review the patch in change.txt."}`. For a role it returns `delegation_required` and a prepared message. No inference has run yet.
4. Add a fresh `messageId` and send the message to `POST /a2a`. You may also construct this message directly after installation.

```json
{"target":"reviewer","text":"{\"skill\":\"---\\nname: reviewer\\ndescription: Review changes.\\n---\\nIdentify missing tests and explain each risk.\"}"}
```

```json
{"jsonrpc":"2.0","id":1,"method":"SendMessage","params":{"message":{"messageId":"review-1","role":"ROLE_USER","metadata":{"useless":{"agent":"reviewer"}},"parts":[{"text":"Review the patch in change.txt."}]}}}
```

Supply `change.txt` in that caller’s workspace first. Inspect the task result and verify any promised file by reading it back. A role stays within the caller’s ordinary A2A rights. Its instructions can influence the model, so review the file before sending it. Roles never modify the signed skill pack. The resident model can request disposable jobs. Persistent registrations and the individual installation and execution steps require explicit A2C or local requests.

## Build a repository worker

For a new build, call `sandbox.status` and use the [agent workflow](OPENSHELL.md#agent-workflow). Supply the revision, builder and optional project directory to `factory.plan`. A successful build still requires `factory.test` to pass. Try the [live smoke test](OPENSHELL.md#verify-a-live-deployment) to exercise a passing worker, a failing suite and caller boundaries.

## Run a repository worker

Send `factory.plan` with `{"target":"reviewer","text":"{\"repo\":\"https://example.org/team/reviewer\"}"}`. A `source_found` reply supplies a revision and backend. Confirm both before proceeding. For `approval_required`, request a reviewed catalog entry for that name and repository. This prebuilt path uses only the reviewed artifact. For GitHub sources use the managed build path above.

1. Plan again with the exact source, for example `{"target":"reviewer","text":"{\"repo\":\"https://example.org/team/reviewer\",\"revision\":\"reviewed-build\",\"backend\":\"native\"}"}`. Use a distinct name if a role already occupies it.
2. On `ready`, install with the same arguments. The registration pins the approval. A changed binding requires a new installation.
3. Call `factory.run` with the name and the task as plain text. The worker receives the text on standard input. Inspect `completed` or `failed` and check the output against your acceptance criteria. A successful exit alone cannot prove correctness.
4. Send `factory.remove` with `{"target":"reviewer"}` when finished. This removes only the registration. The shared approval and any external effects remain.

Use lowercase letters, digits and single interior hyphens for names, up to 64 characters. Each enrollment can register 32 agents. Source JSON and task input are each limited to 16 KiB. The device serializes factory changes. Worker tasks have a 30-second execution timeout and a 32 KiB output limit. A timeout can leave external effects or remote work in progress. Inspect before retrying.

## Prepare a device catalog

A device maintainer or provisioning system prepares the catalog once. **Every caller with factory installation and execution rights can use the approved workers.** Keep the catalog outside caller workspaces. An HTTPS URL identifies the source by exact match. The device relies on the maintainer to verify its provenance.

For a local smoke test on a disposable development device, set `USELESS_HOME` to the same state directory as the running device. These commands create a tiny stand-in worker for the example above. They stop if either file exists. Substitute your reviewed, self-contained executable and actual source details for real work.

```sh
(
  set -euC
  umask 077
  catalog="${USELESS_HOME:?set the device state directory}/factory/catalog"
  mkdir -p "$catalog"
  cd "$catalog"
  printf '%s\n' '#!/bin/sh' 'exec cat' > reviewer.worker
  digest=$(sha256sum reviewer.worker | cut -d' ' -f1)
  printf '{"repo":"https://example.org/team/reviewer","revision":"reviewed-build","backend":"native","architecture":"%s","sha256":"%s"}\n' "$(uname -m)" "$digest" > reviewer.json
)
```

Native workers must match the device architecture and fit within 128 MiB. Use a matching build for a Pi, Debian development container, VM or small server. At execution the device rechecks the approval and verifies the SHA-256 of the private executable copy. It clears the inherited environment and supplies a temporary working directory, `HOME` and a minimal `PATH`. **Native code runs with the service account’s OS permissions.** Use trusted code only. Removing the catalog entry blocks subsequent runs.

## Optional OpenShell backend

For an agent-managed build and sandbox lifecycle, use the [managed sandbox guide](OPENSHELL.md). The following catalog alternative is for an **existing, externally managed sandbox**. It leaves provisioning, policy and cleanup to the administrator.

For a sandboxed worker, install and configure [NVIDIA OpenShell](https://docs.nvidia.com/openshell/latest/how-it-works/sandboxes/overview) separately. Set up a running sandbox, review its network and filesystem policy and place the approved worker at `/workspace/worker` inside it. The service needs the CLI on its PATH and a configured default gateway accessible from its home directory. A separate catalog entry such as `boxed-reviewer.json` selects the sandbox.

```json
{"repo":"https://example.org/team/reviewer","revision":"reviewed-build","backend":"openshell","sandbox":"review-box"}
```

Use the same plan, install and run calls with `backend` set to `openshell`. The adapter passes task text through stdin to `openshell sandbox exec --no-login-shell -n review-box -- /workspace/worker`. There is no fallback to native execution. The sandbox administrator controls the worker contents, isolation, state and gateway. Useless OS does not create or attest the sandbox. The prebuilt adapter test uses a stand-in CLI. The managed build path has separate [live verification](CURRENT_STATUS.md).
