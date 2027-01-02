# From an application template to a monitored service

[Factory how-tos](FACTORY_HOWTOS.md) · [Programs](FACTORY_AUTONOMY.md) · [Continuity](FACTORY_CONTINUITY.md) · [State](STATE.md#software-factory) · [Validation](VALIDATION.md)

**Experimental in the latest release and on `main`.** A resident agent can use the named factory actions. A paired agent can also generate local files, operate a device pool and evaluate service targets. The same caller must own a program’s jobs, releases, schedules, service records and backup slots. Use the exact isolation approved for the task. A separately authorized maintainer agent can provision the device. Project contents cannot grant authority.

## Start a project

The [starter client](../examples/factory/scaffold.py) uses the Python standard library. It creates a new directory and refuses to replace existing files. Run the [template how-to](FACTORY_HOWTOS.md#start-from-an-application-template) or choose one of these inputs.

| Starter | Proposal | Request after delivery |
| --- | --- | --- |
| `api` | Add an integer to a stored total | POST to `/total`, then GET with the same key |
| `web` | Escape a title and render an HTML fragment | POST to `/page`, then GET the saved page. The HTML is response data. Hosting is separate. |
| `worker` | Sort and deduplicate a JSON list | Invoke the worker with an array |
| `scheduled` | Count and sum a batch of numbers | Start the approved schedule for alternating batch execution and snapshot pruning |

`create` generates a project with a placeholder worker and a runnable test. The implementation is in `proposal.json`. Testing the placeholder alone should fail. Treat the demonstration checks as examples. Supply independent acceptance cases before trusting a real application.

1. Stage only the `project` directory as an [approved repository](OPENSHELL.md#public-and-local-sources). Record the full revision, SHA-256 of the exact archive and selected backend independently.
2. Send `factory.prepare` with the source, revision and explicit isolation. Inspect the result under `preparation`. For a monorepo, consider `prepare_options` and repeat preparation under a fresh name after selecting a path. Check `adaptation.required` and `possible_inputs` before adapting a nonstandard entry point. These are suggestions. A missing worker contract requires a source change and another inspection.
3. Check completion, verification, cleanup, source, digest and builder. A matching program under `onboarding.matches` may already be usable. Otherwise, the draft client generates owner files outside the device. For another supported project, replace `--kind api` with `--checks cases.json` containing an array of `{"input":"…","expect":"…"}` strings. The first case also becomes the health check. Avoid private data in the case used for health.
4. Review the generated `templates/<name>.json`, `pipelines/<name>/recipe.json` and `programs/<name>.json`. An authorized maintainer installs reviewed files under the device’s `factory/` directory. Keep private tests and templates out of the editable project. Existing `factory.yaml` files take precedence. Check the exact negotiated contract before approving any operation.
5. Submit the proposal with `factory.objective`. The device prepares the approved archive again, activates a matching recipe, verifies the worker and checks the release before switching. Keep the operation name and poll `factory.progress`. Use `factory.rollout` with the generated `start.json` for a service, then `request.json`. Confirm a completed result before moving to the next operation. For a scheduled starter use `factory.schedule` with `start` after delivery.

The [local exercise](../scripts/maturity_smoke.py) automates staging, owner provisioning and all four delivery paths on temporary devices. It supplies its own test approvals. Running it creates no public history.

## Reconcile a new revision

A continuous program normally starts fresh on a new workflow. For an approved transition set `continuous` and `reconcileUpstream` to true and add the exact previous workflow digest to [approvedHistory](FACTORY_CONTINUITY.md#approve-a-rollback-across-revisions). Recheck the new contract before submitting. The factory compares the original signed snapshot, the current worker edits and incoming files in isolated workspaces. It keeps compatible edits and accepts identical upstream changes. It checks executable modes as well as contents. The repository, project directory, builder, isolation and other approval checks still apply.

Overlapping differences stop the job with `upstream_conflict`. Inspect `upstream_conflicts` on the verification job. Resolve disputed files in a reviewed source revision or deliberately start from the new source with reconciliation disabled. This is a file comparison. It never pushes to the source repository or merges conflicting lines. Historical replay remains subject to revocation.

## Schedule maintenance

Merge the relevant settings into one approved program. This example assumes a continuous Python pipeline named `batch`, an active signed worker, a health case, an editable `requirements.txt` and a matching approved dependency in the offline environment. Choose an actual package and version available there.

```json
{
  "continuous": true,
  "intervalSeconds": 3600,
  "limits": {"snapshotRetentionDays": 7, "dailyObjectives": 12},
  "maintenance": [
    {"kind":"invoke","run":{"input":"[5, 9]","expect":"{\"count\": 2, \"sum\": 14}"}},
    {"kind":"dependencies","goal":"Check the reviewed package update","deploy":false,
     "files":{"batch":{"requirements.txt":"sample==2.0\n"}}},
    {"kind":"prune"}
  ]
}
```

Use `factory.schedule` with `start`, `status` or `stop` under the approved caller. Keep the device web service running. Each interval runs **one** entry, cycling in order. Inspect `last_kind`, `last_operation`, `last_status`, `last_success_ms`, `last_prune` and any `next_action`. Failed operations block the timer. Resolve the cause and recheck permissions before restarting.

- `invoke` needs one pipeline and rollout permission. The configured input and expected output are fixed. Follow the operation by name to collect its result. Ordinary release routing applies, including an active canary.
- `dependencies` requires one continuous pipeline and an active signed change under the current workflow. Use complete manifest replacements, never deletions. Keep the target editable and remove any conflicting file pin only through owner review. Python accepts `requirements.txt`, Node accepts `package.json` and `package-lock.json`, Go accepts `go.mod` and `go.sum`, and Rust accepts `Cargo.toml` and `Cargo.lock`. Select a new exact target in advance. The factory does not query a registry for newer versions. The offline toolchain, ordinary checks and private cases still apply. The resulting signed file set must match the active change plus the supplied files. Unexpected edits block deployment. Set `deploy` to true only for approved delivery with health checks. A repeated deployed target reuses the active worker. Review-only checks can run again and consume budget.
- `prune` needs `limits.snapshotRetentionDays`, rollout and artifact rights. It preserves current, candidate and previous release snapshots. It waits for pending work to clear and records removal totals. It leaves application records, backup slots, jobs and evidence alone.
- `upgrade`, `regression` and `cleanup` remain ordinary objectives. Use `prune` specifically for retention.

## Back up service records

Enable slots in the existing `service` object. Set `backupSlots` to a number from 1 to 8 and set `allowRestore` to true only when this program may replace its stored records. Both default to off. A configuration change requires renewed approval. The new contract must pass authorized service startup before handling requests.

Each successful backup and verification now performs an isolated restore and compares every record. For an automatic drill use [scheduled recovery](FACTORY_APPLICATIONS.md#recovery-and-portability). Use [backup verification](FACTORY_HOWTOS.md#verify-a-service-backup) under the original enrollment. Require `factory.rollout`, `factory.progress` and `factory.artifacts`, an advertised operation and `service_control_ready`. Keep `program_sha256` and isolation pinned. Each call has its own fresh operation name. Reconnect by that same name after a lost response.

| Operation | Input under `backup` | Effect |
| --- | --- | --- |
| `service-backup` | `slot`, plus the existing `sha256` for a replacement | Signs a consistent records snapshot after checking the installed schema |
| `service-verify` | `slot` and preferably the independently saved `sha256` | Verifies the device signature, scope, program, slot and exact migration contract |
| `service-restore` | `slot` and required `sha256` | Replaces records in one transaction on the selected database only while stopped and explicitly enabled |

Example request body for an explicitly authorized recovery after a verified stop. Supply the saved digest through the paired client. Keep a second verified recovery point for the current records when available.

```sh
python3 -B -c 'import json,os; print(json.dumps(dict(program="counter",op="service-restore",backup=dict(slot=1,sha256=os.environ["BACKUP_SHA256"]))))' |
  python3 -B -m examples.factory.program submit restore-counter --isolation container
```

Check the receipt, restart through `service-start` and read a known key. Restore never selects a worker or starts a service. It does not rewind operation receipts. A slot holds up to 16,384 keys and 8 MiB including metadata and signature. The signature authenticates the data. Keep the private files protected and arrange separate encrypted device backups. A device-local slot cannot recover a lost disk or signing identity.

## Move repeatable work

By default the [paired pool](FACTORY_OPERATIONS.md#schedule-across-devices) keeps the original assignment. For work that can safely run twice, add `--failover-after 120` at enqueue and provide at least two distinct verified devices. The configurable delay is 30 to 86,400 seconds after the first failed status poll. Continue ticking or draining. The controller preserves the outage time across restarts. A confirmed response resets the timer.

Eligible jobs are inspection at a full revision, inline Python with expected output, or an archive-pinned project with expected output. Choose explicit container, gVisor or microVM isolation. The controller checks the original enrollment, requested isolation, resources and prior device identities before reassigning. Changed pairing, invalid replies and denied access cannot authorize a switch. The original stays assigned until a replacement qualifies. `--recover` and failover are mutually exclusive. Generation, pipeline changes, publication and service writes cannot be reassigned this way.

Only one result is tracked as current. The previous device might still finish. Inspect `previous_owners` in `pool show`, then check cleanup there when connectivity returns. This is duplicate-tolerant execution with one controller. No state migration, exactly-once execution or multi-host availability guarantee is implied.

## Measure service targets

Use [the paired health client](FACTORY_HOWTOS.md#check-service-targets) with the original verified profile. Schedule one `sample` per minute. `show` reads the local history without polling the device. The reader accepts only the fixed numeric gauges from `factory.metrics` and separates histories by device and enrollment. A changed pairing starts a different series. Each UTC minute retains its latest reading for up to 1,440 slots. A repeated poll does not create a second observation in the same minute.

For each gauge, choose `min` or `max`, `minutes` from 1 to 1,440 and `passPercent` from 1 to 100. A ten-minute target at 90 percent requires at least nine passing readings in ten complete consecutive minute slots ending at the latest reading. Missing readings are unknown. Data older than two minutes is stale. Collection rejects time reversal and a device clock more than five seconds ahead. Monitor the export timestamp separately if the collector stops.

Use `alerts` for breaches, `unknown` for gaps or stale data and `ready` for a complete passing set. A target on `queue_p95_ms` measures sampled rolling percentiles. It cannot establish individual request latency or uptime. Alert on `releases_paused`, `schedules_blocked` and `probes_blocked` for unattended delivery. A collector can expose the numeric Prometheus textfile without exporting job names, credentials or raw requests. This client evaluates targets. The calling agent decides how to notify or gate further work.

## Propose a dependency fix

Agents use the [`dependency-proposal` task](FACTORY_HOWTOS.md#propose-a-dependency-fix). `propose` takes one `finding` and records a single approved dependency change. `recheck` takes the returned `candidate_sha256` and reads the independent rescan and acceptance stored for this reference. `review_only` is the strongest state. Nothing is released or activated.

Read ops: `status`. Write ops: `propose`, `recheck`. The operator record holds `requirements`, `scanner`, `scan` and `max_age` under role `proposer`. The independent `rescan` and `acceptance` live in `factory/native-remote/dependency-proposal/<ref>.json`.
