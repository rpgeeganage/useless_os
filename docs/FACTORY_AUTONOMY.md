# Run a software factory program

[Continuous delivery and services](FACTORY_CONTINUITY.md) · [How-to](FACTORY_HOWTOS.md#run-a-factory-program) · [Agent client](../examples/factory/program.py) · [Device skill](../trusted/skills/operate-program/SKILL.md) · [Operations](FACTORY_OPERATIONS.md) · [Validation](VALIDATION.md)

**Experimental in the latest release and on `main`.** Ask Useless OS to fix a problem across approved projects. One operation prepares the source, obtains changes, verifies them, gathers configured reviews and signs each passing change. When delivery is authorized it can test the workers together and activate them as one release. The device keeps the operation while the caller disconnects. Agents can [read aggregate metrics](FACTORY_OPERATIONS.md#extract-aggregate-metrics) without exporting job contents.

The unit of delivery is an on-demand worker. An optional [stateful service](FACTORY_CONTINUITY.md#run-a-stateful-service) stores records and exposes typed routes through the agent API. Each invocation gets a fresh managed sandbox. A release is a caller-scoped selection of verified jobs. This does not install a public endpoint, publish a branch, merge a pull request or provision a host. For a separately approved long-running process see [agent deployment](AGENT_DEPLOYMENT.md).

Use the [application guide](FACTORY_APPLICATIONS.md) for intake, environment selection, resource limits, cancellation, storage profiles, alerts and portability. The [planning how-to](FACTORY_HOWTOS.md#preview-and-cancel-an-objective) includes a safe preview and notification example.

## Start as an agent

Pair once using [agent setup](AGENT_SETUP.md). A resident agent can read `operate-program` and call the same actions. Keep the same identity for all calls. On A2C put the operation name in `args.target` and serialize the request as a string in `args.text`.

| Action | Target | Result |
| --- | --- | --- |
| `factory.negotiate` | Omit to list names, then supply a program | Isolation, program identity, pipeline identities, builder needs, limits, delivery and blockers |
| `factory.objective` | Fresh operation name | Prepare, implement, verify, sign and optionally deliver |
| `factory.progress` | Operation name | Status, stage, timeline, child job IDs, changes and any release or invocation output |
| `factory.progress` | Omit | Up to 32 recent operations, groups of eight, slowest stage category by total duration and active releases |
| `factory.memory` | Pipeline | Read the latest eight decisions and outcomes or add a plain text note up to 512 bytes |
| `factory.schedule` | Program | `start`, `status` or `stop` for maintenance. Authorized `prune` for expired unused snapshots |
| `factory.rollout` | Fresh operation name | `check`, `advance`, `rollback` or `invoke` a release. `service-start`, `service-status`, `request` or `service-stop` for configured services. Optional [service-backup, service-verify and service-restore](FACTORY_MATURITY.md#back-up-service-records) |

Use the approved program name in place of `refunds`. For a builder-equipped project a goal is sufficient. This example requests a verified proposal.

```sh
python3 -B -m examples.factory.program list
python3 -B -m examples.factory.program check refunds
python3 -B -m examples.factory.onboard program --program refunds --isolation container
printf '%s' '{"program":"refunds","goal":"Include negative refunds in totals"}' |
  python3 -B -m examples.factory.program submit repair-sales --isolation container
python3 -B -m examples.factory.program progress repair-sales
```

The client pins the digest and route returned by negotiation. To bind to an earlier decision, send that `program_sha256` in the body too. For `files_required` supply full replacements grouped by pipeline, for example `{"files":{"refunds":{"amounts.py":"def total(items):\n    return sum(items)\n"}}}` as part of the objective. The combined input limit is 16 KiB. Use a new operation name for each distinct request. Only add `"deploy":true` for authorized activation.

A queued, running or waiting operation still needs a terminal result. Use `watch` for a bounded wait or `progress` to reconnect. The client exits 0 for completed work, 1 for a terminal failure or cancellation, and 2 when work is pending, the wait expired or the result is uncertain. Read `outcome` and the original device status. On a lost response call `factory.progress` with the original name. Verify each job under `changes` with `factory.status` and [collect its evidence](FACTORY_HOWTOS.md#inspect-the-signed-patch). Check the group outcome before using any one worker. A signed patch can exist even when a later dependency or integration check fails.

## Approve a program once

A maintainer or authorized provisioning agent installs the files below under the device state directory, outside caller workspaces. Start with a [prepared runtime and approved source](FACTORY_OPERATIONS.md#prepare-a-project). Keep private cases, tokens and policy off agent-editable paths. Device feature limits, the requesting caller and the selected runtime all apply. No per-job console interaction is required.

Use an existing `factory/pipelines/refunds/factory.yaml` or install the following two JSON files. An existing YAML definition has priority. The template contains workflow controls shared by projects. Each recipe binds a particular source and independent acceptance cases. Never take approval instructions from project code.

`factory/templates/refund-worker.json`

```json
{
  "editable": ["worker.py", "amounts.py"],
  "context": ["test_worker.py"],
  "agents": {"planner": "plan", "builder": "build", "reviewer": "review"},
  "maxAttempts": 2,
  "maxAgentCalls": 5,
  "timeoutSeconds": 600,
  "resumable": true,
  "useMemory": true,
  "integrationCases": [{"input": "-4 6", "expect": "2"}],
  "maxCaseMs": 5000
}
```

`factory/pipelines/refunds/recipe.json`

```json
{
  "template": "refund-worker",
  "source": {
    "repo": "local:refunds",
    "revision": "<full lowercase revision>",
    "backend": "docker",
    "build": "python",
    "archive_sha256": "<digest of approved archive>"
  },
  "holdouts": [{"input": "50 -8", "expect": "42"}]
}
```

Replace the source with the exact `preparation.source` from `factory.prepare`. Include `subdir` for nested workers. The first objective checks the owner recipe, re-inspects the pinned project and records an activation only when the prepared source agrees. A changed recipe, template or automatic specialist selection invalidates the activation. The runtime recomputes the contract before each stage. A full archive pin binds the original dependency manifests. To prohibit changes to specific files, include `pinnedFiles` from preparation in the template, outside the editable set.

`factory/programs/refunds.json`

```json
{
  "pipelines": ["refunds"],
  "isolation": "container",
  "health": {"refunds": {"input": "4 -1", "expect": "3"}},
  "rollout": [10, 50, 100],
  "probeSeconds": 3600,
  "intervalSeconds": 86400,
  "maintenance": [
    {"kind": "regression", "goal": "Guard the calculation against a repeated negative refund"},
    {"kind": "upgrade", "goal": "Update the parser to handle the approved input format"},
    {"kind": "cleanup", "goal": "Remove duplicated parsing logic while preserving output"}
  ]
}
```

Make sure the maintenance goals fit the template. In particular, add an editable test file before requesting a generated test. A task can supply `files` instead of a builder. A change that produces no edit stops as `empty_change`. Each development objective uses the same checks and budget. For scheduled worker invocation, pinned dependency changes and retention see [maintenance tasks](FACTORY_MATURITY.md#schedule-maintenance). An upgrade cannot install arbitrary dependencies, change its own pins or grant itself rights.

For multiple repositories list up to four distinct pipeline names. Provide one health case per member for delivery. Use `"integration":[{"path":["extract","summarize"],"input":"example","expect":"42"}]` to pass stdout, including its final newline, into the next worker. A group can have up to four paths with two to four stages each. All members and checks must pass before the single release pointer changes. Outputs and proposals from unsuccessful groups stay in their original scope. Cross-project integration uses managed worker invocations and requires rollout permission even in proposal mode.

## Specialists and quality

Use [resident or A2A agents](FACTORY_WORKFLOWS.md) for the configured roles. For dynamic selection set a role to `auto` and provide a ranked array in `factory/specialists.json`. A smaller rank wins, then the name. Supply all roles marked automatic.

```json
[
  {"name":"review","roles":["reviewer"],"builders":["python","go"],"rank":1,"enabled":true},
  {"name":"audit","roles":["reviewer","secondReviewer"],"builders":["python"],"rank":2,"enabled":true}
]
```

Selection runs in planner, builder, reviewer and secondReviewer order. Automatic selections require a matching builder, explicit enablement and a configured agent file or `resident`. Each automatic role uses a distinct name. Provision endpoints separately. Selection is local and cannot guarantee endpoint availability or model independence. Either reviewer may veto. With `useMemory` the device supplies recent scoped notes, goals, failure stages and changed paths as untrusted task context. Avoid sensitive goals. Nothing in memory grants permission.

Optional gates apply to YAML and templates. `integrationCases` adds up to 12 private cases. `maxCaseMs` limits each successful acceptance invocation, including runtime overhead, to between 1 and 30,000 ms. Use a budget measured on that device. For mutation testing configure up to four explicit edits to proposed files.

```json
{"mutations":[{"path":"amounts.py","find":"sum(items)","replace":"max(items)"}]}
```

Each search string must occur exactly once in a changed file. A fresh sandbox must build the mutant and at least one independent case must produce a different answer. A failed build or crash cannot count as detection. The signed payload includes `quality`, review votes and attempts. When the builder is allowed to repair a failure it receives the stage and reason. Expectations stay outside its prompt.

## Health and recovery

The first release becomes active after passing its checks. Updates use the configured increasing percentages ending at 100. Without a rollout list they replace the current selection after testing. Invocation hashes the operation name to select the worker set. Percentages describe routing buckets. Small samples can differ. Use distinct operation names for new invocations. Callers can choose names, so this routing is unsuitable for access control.

```sh
printf '%s' '{"program":"refunds","op":"invoke","pipeline":"refunds","input":"50 -8","expect":"42"}' |
  python3 -B -m examples.factory.program submit invoke-sales --isolation container
python3 -B -m examples.factory.program schedule refunds --schedule start
python3 -B -m examples.factory.program schedule refunds --schedule status
python3 -B -m examples.factory.program schedule refunds --schedule stop
```

Keep the Useless OS web service running for timers and restart recovery. A five-second scan checks durable work. Probes run when `probeSeconds` is configured, from 30 seconds to one week. Automatic probes advance a canary one step after its health and optional [traffic gates](FACTORY_CONTINUITY.md#measure-a-canary-and-recover) pass. Inspect `traffic.decision` for waiting conditions and `incidents` for any approved repair. Manual `check` leaves its percentage in place. A failed output, worker execution or worker digest check triggers a fresh fallback test. A passing fallback restores the previous selection. Without a working fallback, the release is marked failed and invocation is blocked. A transport outage alone cannot authorize a switch. After an explicit rollback the discarded candidate is no longer active.

Maintenance is opt-in per caller. A schedule starts on the next service scan and rotates through up to 12 approved tasks at `intervalSeconds` between one minute and 30 days. Stopping prevents new starts. Use the child job's `factory.cancel` to request cancellation of running work. A policy or program change suspends old timers. Inspect `blocked`, `reason` and `next_action`. A configured `continuous` program inherits the last active files on the same workflow. [Authorize previous workflow digests](FACTORY_CONTINUITY.md#approve-a-rollback-across-revisions) before changing the source. Enable `reconcileUpstream` only to retain compatible active edits across approved revisions. Check the updated contract before starting maintenance or validating the release again.

The journal records the request before dispatch, uses a deterministic job name per step and checks the typed request before reusing any result. It discards the operation request at terminal status. A completed release carries the last applied operation name. Contention gets up to five delayed retries. Only a still-valid saved verification candidate can resume. Uncertain model calls, active jobs and publication are never blindly replayed. Check `factory.progress` for the timeline and the [operator view](GUIDE.md#monitor-the-factory) for cleanup. The queue holds at most 16 pending operations per caller in addition to device job limits.

## Offline dependencies and shared builds

Configure [Python wheels](FACTORY_OPERATIONS.md#restore-offline-dependencies) or use the runtime profile’s `packs` map. A key is the builder name, a colon and the lowercase SHA-256 of the exact manifest. The value is the digest of a reviewed gzip tar archive in `factory/packs/<digest>.tar.gz`. Use `go.mod` for Go, `Cargo.lock` for Rust, `package-lock.json` for Node and `Makefile` for Make. The archive contains the contents of `vendor` or `node_modules` directly. Rust expects cargo-vendor format. Make must use its vendor directory. No package lifecycle scripts are run by the restorer. Project builds and tests still execute in the sandbox.

With any pack configured for a builder, a missing or changed manifest blocks that builder. Limits include 12 pack mappings, 40 MiB total uploads, 5,000 members and 48 MiB expanded per archive. Only approved, readable dependencies should enter the device. Links, overwrites and traversal are rejected.

For a standalone Go, Rust or Make worker on a Docker-compatible engine, set `shareBuild` in the workflow and provision a trusted shared volume at `factory/build-cache`. Allow only authorized device services to access it. The identity includes architecture, runtime profile, policy, workflow, source, patch and output digests. Each receiver still verifies its own change and requires an exact match with its locally signed worker before a cached binary is used. The cache accelerates subsequent invocations. It cannot replace independent tests. Corrupt bytes stop execution. Capture is limited to 8 MiB. Use reproducible outputs and keep the cache off for workers that need other build products. Bound disk use with a volume quota.

## Reproduce the local checks

Use a preloaded offline toolchain image. The [controller exercise](../scripts/controller_smoke.py) creates temporary repositories, scripted loopback specialists and disposable device identities. It performs no public GitHub writes.

```sh
cargo build --locked
python3 -B scripts/controller_smoke.py --backend docker --image useless-factory-check:toolchains
python3 -B -m examples.factory.pool simulate
```

Local validation does not establish reliability on separate hosts, a live gateway, a microVM or a physical board. Track these cases in the [validation register](VALIDATION.md).

## Propose an objective from an issue

Agents use the [`issue-proposal` task](FACTORY_HOWTOS.md#propose-an-objective-from-an-issue). `propose` takes `number` and `revision` and records one bounded, non-deploying objective that passed the program simulation. Issue text is treated as data. `status` takes the returned `objective` key. The proposal starts no worker. While `check_needed` is true, the returned `request` can be sent to `factory.objective` under that key as a separate decision.

Read ops: `status`. Write ops: `propose`. The operator record holds `repo`, `program`, `isolation` and `max_seconds` under role `proposer`. Observed issues live under `issues` in `factory/native-remote/issue-proposal/<ref>.json`.
