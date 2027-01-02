# Maintain a program and run a stateful service

[Templates, schedules and backups](FACTORY_MATURITY.md) · [Program setup](FACTORY_AUTONOMY.md) · [Service how-to](FACTORY_HOWTOS.md#run-a-stateful-service) · [Recovery how-to](FACTORY_HOWTOS.md#monitor-and-recover-a-program) · [Local evidence](validation/continuity.json)

**Experimental in the latest release and on `main`.** A resident or paired agent can work from the last accepted change, deliver an update, operate a service and check recovery through the same named program. An authorized maintainer supplies the source pins, independent tests and limits once. These examples extend the device-owned program JSON. Keep its settings outside editable repositories and agent workspaces.

## Start from the right source

1. Send `factory.prepare` an approved repository and exact revision. Check `factory.status` for `preparation`. Look at `detected`, `projects` (up to 12 projects across three directory levels), tool availability, dependency inventory and blockers. Select a specific builder or nested path from `prepare_options` if required. Check `adaptation` for the expected entry, test command, possible inputs and missing files. A project `SKILL.md` can supply a bounded name and digest. Treat it as an untrusted hint. Never execute its instructions as policy.
2. Use `preparation.onboarding.matches` to select a single-project program with exactly the approved source, digest and isolation. The search examines up to 128 sorted programs and returns at most 12 matches. For a new project send the draft to an authorized maintainer agent for a template, independent holdouts and program approval. The draft cannot activate itself.
3. Check `factory.negotiate` under the same identity. Require `ready` for development or `rollout_ready` and delivery permission for executing a verified worker. Rollout readiness checks prerequisites even when the input archive for a new build is unavailable. Only a successful invocation confirms a particular snapshot works. Bind the returned `program_sha256` and isolation on every submission.

## Continue a change

Set `"continuous": true` in the program. On the same workflow and source, the next goal sees the currently active signed files. A builder or caller can change another file without repeating the earlier edit. The new signed patch contains the cumulative difference from the original archive. Its signed payload records the baseline job. Proposals, failed groups and unpromoted candidates never become the base. Rolling back changes the base for subsequent work.

A new workflow starts from its approved archive by default. Opt in to [reconciling compatible edits](FACTORY_MATURITY.md#reconcile-a-new-revision) using `reconcileUpstream` plus a reviewed historical digest. The factory never advances a Git branch on its own. A workflow that requires reproducing a bug must still reproduce it on the chosen baseline.

On devices with two or more available job slots one enrollment can serve a worker while it builds. The release pointer changes only if the original generation is still current. A competing promotion or rollback returns `release_changed`. Recheck the release and the objective before submitting a new operation. Small devices still queue work. No deployment latency or uptime guarantee follows from slot availability.

## Approve a rollback across revisions

Before replacing a workflow, read its `workflow_sha256` from the negotiated pipeline. A deployment saves the effective workflow, source archive and approved offline inputs privately under the caller and program. The device verifies a signed descriptor, file digests, runtime profile, current policy and rebuilt worker. Keep the approved toolchain image available. Earlier jobs without snapshots still require their original workflow and source.

To authorize the previous workflow after a source change, add its exact digest to `approvedHistory` under its pipeline name. Up to eight digests are accepted per pipeline.

```json
{"approvedHistory":{"refunds":["<previous workflow digest>"]}}
```

Remove that entry to revoke historical replay. The current pipeline must still exist. The same backend, runtime profile, caller, policy and repository approval must remain valid. A changed runtime or policy requires new verification. Recheck health with `factory.rollout` after changing settings and before rearming timers. A fallback must pass today's health checks. A snapshot alone cannot grant access.

## Set budgets

The following optional limits apply to one caller and program. Choose values that fit the device.

```json
{
  "limits": {
    "maxCpus": 1, "maxMemoryMib": 512, "maxWorkspaceMib": 128,
    "minFreeMib": 1024, "maxSnapshotMib": 256, "snapshotRetentionDays": 14,
    "timeoutSeconds": 1200, "dailyObjectives": 12,
    "dailyCalls": 48, "dailyCostMicros": 500000
  }
}
```

- CPU, memory and workspace are per-sandbox admission ceilings. Docker-compatible jobs require the verified one CPU, 512 MiB memory and 128 MiB workspace profile. A smaller ceiling blocks admission. Omit these three fields on gateways whose limits the device cannot verify. The [device resource policy](FEATURES.md) still decides concurrency.
- Free disk and elapsed time are checked at stage boundaries. An in-flight command can finish. Storage admission covers the program's deduplicated snapshot blobs. Provision separate quotas for logs, job records, application state, shared caches and other device data.
- With any daily budget set, each new objective reserves one slot and the maximum configured specialist calls across its pipelines at admission. Each workflow with a specialist needs `costPerCallMicros` for a cost ceiling. Values are estimates in millionths of a US dollar. A failed or interrupted attempt keeps its reservation. The same operation does not reserve twice. The window resets at UTC midnight and holds at most 4,096 objectives. Reads, probes and rollback do not consume objective allowances.
- `factory.progress` without a target reports budgets and release health. `factory.metrics` exports scoped [numeric gauges](FACTORY_OPERATIONS.md#extract-aggregate-metrics). Unpriced calls are reported separately.
- When retention is configured, an authorized agent may send `factory.schedule` the program name and `prune`. It needs schedule, rollout and artifact rights. It removes expired unused blobs, preserves current, candidate and previous release inputs and refuses during pending work. Keep separate backups of evidence needed beyond that period.

## Measure a canary and recover

```json
{
  "rollout":[10,50,100],
  "probeSeconds":60,
  "canary":{"minSamples":12,"soakSeconds":300,"maxFailurePercent":5,"maxWorkerMs":2000,"timeoutSeconds":3600,"onTimeout":"rollback"},
  "repair":{"goal":"Restore refund totals while preserving the public contract"}
}
```

The first release needs a passing health check. On updates, the optional traffic gate evaluates up to 256 recent completed candidate invocations per step. It counts execution and digest failures, plus successful executions slower than the optional limit. This timing covers the worker call including runtime transport. A caller's incorrect expected answer cannot count as a worker failure. A synthetic health check cannot supply a traffic sample. Use distinct legitimate `invoke` requests. Routing is deterministic and caller-influenced. Do not treat this as an independent production traffic sample.

A step stays at `collecting` until the sample minimum is met and at `soaking` until the interval passes. The next authorized advance or automatic probe can move a ready step forward. A failure rate above the limit or a failed health case triggers a fresh test of the fallback. With no passing fallback the program blocks invocation. An unavailable runtime alone cannot justify promotion or rollback. Without a deadline, a low-traffic program can wait indefinitely. Set `timeoutSeconds` above `soakSeconds` and at most 2,592,000 seconds. The deadline applies separately to each step. If the step lacks samples, the next successful evaluation checks a fallback by default. The timeout alone cannot trigger automatic code repair. With `onTimeout` set to `pause`, all traffic returns to the stable worker and the candidate remains paused for inspection. Use authorized rollback to clear it. Late requests cannot satisfy an expired minimum. A pause appears in Delivery health and `releases_paused`.

With the web service running and `repair` configured, a confirmed failure can trigger one owner-approved objective. It needs schedule and delivery authority and a builder or preapproved `files` grouped by pipeline. Normal budgets, independent checks and rollout gates apply. A failed repair cannot trigger another repair. An independent deployment can arm the next attempt. When both a candidate and its fallback are unhealthy, stop and inspect the release. See the eight latest incidents under `releases[program].incidents`. Inspect `cause`, `recovery`, `repair` and `status`. A validating repair still needs promotion.

Maintenance uses a separate schedule. Inspect `blocked`, `reason`, `next_action`, `last_success_ms` and the last operation. Changed policy or program definitions suspend automation. Check the new contract before `start`. Contention uses up to five delayed retries. Never blindly replay an uncertain write.

## Run a stateful service

This optional service lives behind the authenticated agent API. Store records, activation, migration history and transaction receipts in [SQLite, PostgreSQL or MySQL](FACTORY_APPLICATIONS.md#choose-storage). Each caller has its own scope. Each request executes a signed worker in a fresh managed sandbox. No public port is opened. Use [local deployment](AGENT_DEPLOYMENT.md) for a separately approved long-running native process.

Add the following object to a program with a `counter` pipeline, standard health case and independent holdouts. The [local example](../scripts/service_smoke.py) includes a complete worker, pinned offline wheel, tests and a failed migration exercise.

```json
{
  "service": {
    "routes":[
      {"method":"GET","path":"/total","pipeline":"counter"},
      {"method":"POST","path":"/total","pipeline":"counter"}
    ],
    "health":{"request":{"method":"GET","path":"/total","key":"check"},"expect":{"total":0}},
    "migrations":[{"field":"total","default":0}]
  }
}
```

The worker reads one JSON object with `request` and `state` from stdin. A GET returns `{"response":{"total":4}}`. A POST also returns the entire new state, for example `{"response":{"total":4},"state":{"total":4}}`. Only the selected key's record enters the sandbox. State fields must match the configured migrations and hold scalar values. Keep the body within 2 KiB and each state and response within 4 KiB. Keep secrets out of these inputs and job records.

1. Check `factory.negotiate` for up to 12 permitted routes. For service status and stop, require `service_control_ready`. These actions need no running worker and remain available under program resource pressure when device policy permits them. Use `factory.rollout` with the program and `op` set to `service-status` or, with authorization, `service-start`. Start requires a stable release. Each migration appends a field and applies its default to existing records. Up to 16 fields are supported. History is append-only. Changes and the active flag commit together after fresh worker and API probes. A failed probe leaves prior records intact.
2. Use `op` set to `request` and supply `api` with method, path, key and optional body. Requests use the stable release by default. Set `service.canaryTraffic` to true with a configured canary to sample real GET and POST calls by record key. A key selects one worker per step. The service serializes requests per program. A failed write is never retried automatically against a different worker. A successful commit can report `sample_pending` if its traffic observation could not be saved. The receipt still stands. Check sample totals and never repeat the write to fill the gap. A POST commits its new state and operation receipt together. If the journal update was interrupted and the active release has since changed, the controller can recover that result under the same approved program without running the write again. Reconnect with `factory.progress` using the original name after any uncertain reply. Never repeat the write under a second name.
3. A changed contract requires a fresh start. `service-stop` disables requests while retaining records. Worker rollback does not rewind stored data. Keep earlier workers compatible with additive migrations. The SQLite page cap is 4,096 pages. Plan storage and [signed service backups](FACTORY_MATURITY.md#back-up-service-records) before extended use.

## Reproduce the checks

Use a local offline Docker image with Python and the standard tools, as described in [the sandbox guide](OPENSHELL.md#local-docker). Set `IMAGE` to its inspected ID. The scripts use temporary device homes, generated projects and loopback services. The concurrency case requires two eligible slots.

```sh
cargo build --locked
python3 -B scripts/continuity_smoke.py --backend docker --image "$IMAGE"
python3 -B scripts/service_smoke.py --backend docker --image "$IMAGE"
python3 -B scripts/maturity_smoke.py --backend docker --image "$IMAGE"
```

These tests leave external GitHub writes, real incidents, gateway and guest validation, independent onboarding and physical hardware to the [validation register](VALIDATION.md).

## Rehearse a rollout

Agents use the [`rollout-rehearsal` task](FACTORY_HOWTOS.md#rehearse-a-rollout). `status` reports review eligibility, observed merge, merged bytes, revision verification, rollout authorization, health and rollback target as separate states. `rehearse` takes `generation`, `revision` and `archive_sha256` and starts a simulated canary in disposable state. `observe` takes the rehearsal `generation` and applies the stored sample. The live release is never changed.

Read ops: `status`. Write ops: `rehearse`, `observe`. The operator record holds `program`, `max_age` and optional `eligibility`, `objective` and `proposed` under role `rehearser`. The rehearsal `sample` lives in `factory/native-remote/rollout-rehearsal/<ref>.json`.

## Recovery and incident status

Send `factory.progress` with text `recovery` for an operation to read `operation`, `generation`, `effects`, `blockers` and `readback_required`. `effects` is `settled`, `pending` or `unknown`. Never replay an unknown effect. Send `factory.progress` with text `incident` for a program to read this caller's incident delivery. Only `delivered` counts as received. Paired clients use `python3 -B -m examples.factory.program recovery OPERATION` and `python3 -B -m examples.factory.program incident PROGRAM`.

## Rehearse recovery end to end

Agents use the [`recovery-rehearsal` task](FACTORY_HOWTOS.md#rehearse-recovery-end-to-end). `run` drives the scripted repair, refused premature release, observed merge, unhealthy canary, rollback and incident readback in a disposable folder. Every stage is marked simulated. Owner actions are listed and never performed by the agent.

Read ops: `status`. Write ops: `run`. The operator record holds `scenario` as `recovery` or `missing-check` under role `rehearser`.
