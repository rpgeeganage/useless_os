# Operate the agent software factory

[How-tos](FACTORY_HOWTOS.md) · [Device workflows](FACTORY_WORKFLOWS.md) · [Isolation](ISOLATION.md) · [Validation](VALIDATION.md)

A resident or paired agent can inspect an approved source, propose a change, run checks and collect evidence. A [device program](FACTORY_AUTONOMY.md) can coordinate changes and operate a release through native actions. The optional cross-device controller is a Python client in a reviewed checkout. Run it under a dedicated account that owns the approved profiles. A routine job never needs the console.

The device owns its runtime, source approvals, holdouts, agent endpoints, signing key and call budgets. A controller maintainer authorizes target policies. Keep these files outside agent workspaces. A caller with local write access to the controller account can change its policy. Keep credentials, private inputs and the controller directory out of repositories.

## Prepare a project

Read the [intake and approval rules](FACTORY_CONTINUITY.md#start-from-the-right-source) for nested projects, skill hints and exact program matches. A paired agent can [create a starter or draft owner files](FACTORY_MATURITY.md#start-a-project) after successful inspection.

Check `factory.onboard` with target `prepare` and the desired isolation. Send `factory.prepare` a unique target and JSON text with `repo`, `revision` and `isolation`. Use a staged `local:` alias or an approved GitHub source with a full lowercase Git revision. Optional fields are `subdir` and `build`. Check `factory.status` on the same enrollment. A direct CLI call waits. An A2C submission usually returns while queued.

The device validates the archive in a disposable sandbox, detects worker contracts, checks selected tools and reads manifest data without executing the project's setup, build or tests. The image needs Python 3 with its standard library even for other languages. The extractor accepts up to 10,000 ordinary files and directories, 24 MiB compressed and 64 MiB expanded, with a common enclosing directory. It rejects links, traversal and Git metadata. A result can still fail later because of a missing transitive dependency, an incompatible compiler or a failing test.

| Builder | Detection or required files | What to check |
| --- | --- | --- |
| Python | `worker.py` and discoverable `test*.py` | Unittest must execute at least one test. Inspect exact requirements separately. |
| Node.js | `worker.js` and `test_worker.js` | Vendor any imports needed offline. |
| Go | `go.mod` and Go sources | Build the worker command with the local toolchain. |
| Rust | `Cargo.toml` and `Cargo.lock` | The frozen build must produce a binary named `worker`. |
| Make | `Makefile` | Provide build and test targets and an executable named `worker`. Review editable paths explicitly. |

Read `preparation.detected`, `builder`, `missing_files`, `missing_tools`, `dependencies`, `inventory`, `commands`, `source` and `blocked` where available. Choose a builder explicitly for mixed repositories. On failure, keep the original report and confirm cleanup. Commands are explanatory data. The device selects the actual command from its fixed builder list.

For an approved task, the [project client](../examples/factory/project.py) accepts the same JSON on stdin. Add `task` and `expect` and use `python3 -B -m examples.factory.project sample --run`. It checks `inspect-sample` before passing the inspected `source`, including `archive_sha256`, to `factory.submit` as `sample`. A changed archive stops execution. After a lost reply inspect both names before retrying.

For changes, `preparation.pipeline` is a draft. The maintainer agent reviews the editable files, the source digest and the proposed manifest pins. Add private `holdouts`, then install the approved [workflow](FACTORY_WORKFLOWS.md). An empty holdout list fails validation. For complex projects select an appropriate subdirectory or adapt the worker contract first.

## Restore offline dependencies

The optional `wheels` map in a device runtime profile binds normalized exact Python requirements to reviewed, lowercase SHA-256 digests. Prepare public, redistributable, dependency-free pure Python wheels in `factory/wheels` under the device state directory. Each filename is its digest followed by `.whl`. The following maintainer example assumes the wheel has already been reviewed.

```sh
digest=$(shasum -a 256 "${WHEEL:?Set WHEEL}" | cut -d ' ' -f 1)
mkdir -p "${DEVICE_HOME:?Set DEVICE_HOME}/factory/wheels"
install -m 600 "$WHEEL" "$DEVICE_HOME/factory/wheels/$digest.whl"
printf '{"wheels":{"example==1.0":"%s"}}\n' "$digest"
```

Merge that field with the existing profile, replacing the example name and exact version. Normalize the name to lowercase and replace each run of dots, dashes or underscores with a single dash. The device allows 12 entries and 16 MiB compressed in total. A wheel may contain up to 1,500 entries and 12 MiB expanded. The sandbox checks the digest, name, version, `py3-none-any` tag and pure library marker. It rejects links, path escapes, overwrites, `.pth`, native libraries, data relocation and transitive requirements. No installer hooks or network resolver run.

All wheels in a configured profile may enter a sandbox. Use only material every approved caller on that route can read. A Python survey reports installed, restored or missing pins in `requirements.txt`. Managed workflow builds also enforce the supported pins. Without a wheel map, every listed requirement must already be available at the exact version in the image. Other builders can restore [approved dependency packs](FACTORY_AUTONOMY.md#offline-dependencies-and-shared-builds). Otherwise provide dependencies in the image or approved source. A partial inventory is never an assertion of completeness.

## Require quality checks

An authorized maintainer can add fields under `spec` in a [Python pipeline](FACTORY_WORKFLOWS.md). The reviewer names refer to configured device agents. Both calls consume the existing budget.

```yaml
  minCoveragePercent: 85
  agents:
    reviewer: correctness
    secondReviewer: operations
  maxAgentCalls: 4
```

The minimum is an integer from 1 through 100. The test process traces executable lines in `worker.py` during unittest discovery and execution. The score is rounded down. Child processes and other modules are outside this metric. Project code shares the interpreter with the trace. Treat it as a regression signal and keep the independent holdouts in a fresh sandbox.

Use `python3 -B -m examples.factory.regression` with up to 12 public input and expected output pairs. It emits a JSON file map for `test_generated.py` and never runs project code on the controller. Include it only if that file is editable or add the generated tests to the approved source. Keep hidden cases out of prompts, generated tests and project memory.

A second reviewer requires a different configured name and a first reviewer. Distinct names alone cannot establish independence. Both see the same proposed change. A veto rejects it. A configured builder may correct the change within the original attempts, time and call limits. Inspect `coverage_percent` and `review_votes` on the job and signed evidence. A disagreement never grants permission to publish.

## Schedule across devices

Pair each device once through [agent setup](AGENT_SETUP.md). Use a private Linux or macOS controller with Python 3.12 or later. The controller uses authenticated A2C over HTTPS or a loopback tunnel. It rechecks the device identity, origin and enrollment before use. The SQLite journal lives in `~/.config/useless-os/controller` under the controller account. It stores queued source privately until terminal status. It never stores the paired bearer tokens. Project names organize work in one trust domain.

For pipeline jobs include `workflow_sha256` from the selected `factory.onboard` result. Pass `--cpu`, `--ram-mib`, `--disk-mib` and `--seconds` to `enqueue` for placement. The controller subtracts current reservations, prefers spare slots for longer work and keeps 256 MiB free beyond projected storage use. Three readings over at least a minute enable a linear forecast over the larger of five minutes and the requested duration. These are admission estimates. Runtime limits still apply.

Start with [the queue example](FACTORY_HOWTOS.md#schedule-work-across-devices). All commands below run from the reviewed checkout.

| Command after `python3 -B -m examples.factory.pool` | Agent behavior |
| --- | --- |
| `compose prepare repair evidence --pipeline refunds --isolation container` | Check the ordered steps, skills and missing rights using the active profile. No job starts. |
| `enqueue totals-once --project sales --profiles edge server --tier compact --priority 2 --recover` | Read one normal job on stdin with explicit isolation. Bind up to eight eligible profiles. The job and project names use lowercase kebab case. |
| `withdraw totals-once` | Withdraw a waiting job before assignment. Once submitted use the device cancellation policy. |
| `tick --reserve 1` | Poll recorded owners, then dispatch once. Reserve one slot for priority 3 on devices with multiple slots. |
| `drain --reserve 1 --wait 120` | Repeat until all tracked requests settle or the time limit expires. A device call can finish after the polling deadline. |
| `show` or `history sales` | Read states, original owners and summaries. History includes up to 32 recent project decisions. |
| `remember sales` | Store a short local decision from stdin. Treat it as context, never as executable instructions or authorization. |
| `maintain` or `maintain --apply` | Report storage pressure and database integrity. With explicit apply, compact clear terminal summaries older than 30 days. Keep deduplication records, unresolved work and decisions. |
| `simulate` | Exercise placement, reservation, an unavailable route, outage and reconnect without devices. |

The scheduler ages priorities 0 through 3 every five minutes and favors less active projects at equal priority. It prefers the smallest eligible tier and then the least occupied device. Specify the same approved pipeline semantics on each eligible device. For stricter placement, limit the profiles to a single reviewed device. Device capacity and caller-visible jobs inform placement. Other controllers can still consume slots. Device admission remains authoritative. The wait estimate is a serial approximation from locally completed jobs, excluding blocked time. It is absent without samples.

The journal records the chosen owner before sending. Reopening the controller polls the same job. After a lost reply it sends the original request JSON to `factory.status`. The device compares the typed request with its saved fingerprint and returns `request_matches` on agreement. A mismatch or unavailable confirmation leaves `unknown` assigned. Verify the original device and enrollment before any manual reconciliation. An opted-in `--recover` allows one `factory.resume` for a confirmed interrupted, resumable candidate, or one cleanup attempt on terminal, nonresumable work. It never republishes or starts a replacement. A completed job still needs a matching result and clear cleanup. Inspect the controller response after every drain. Exit 2 indicates a pending queue or a blocked request. Exit 1 indicates an unsuccessful job in the drained batch.

Only an explicit [failover delay](FACTORY_MATURITY.md#move-repeatable-work) permits reassignment after repeated transport loss for approved repeatable offline work. Never combine it with `--recover`. A previous execution may still finish.

## Bind a delivery target

This delivery mechanism activates a standalone Python worker for on-demand sandbox calls. The controller stores its signed packet and the previous selection. The destination receives the verified Python for each call and removes the sandbox afterward. Persistent host services use [agent deployment](AGENT_DEPLOYMENT.md).

A controller maintainer builds the local verifier with `cargo build --locked --example verify_factory`. Prepare two verified profiles, an independently pinned source public key, the approved caller scope digest and the workflow digest. Confirm them against the device owner’s policy and [verified evidence](FACTORY_HOWTOS.md#inspect-the-signed-patch). Keep the target in the maintainer’s private controller account. Use the following structure for `target.json` and replace all values with approved settings.

```json
{
  "source": "edge",
  "destination": "server",
  "pipeline": "totals",
  "source_isolation": "container",
  "isolation": "container",
  "public_key": "<trusted device public key in hex>",
  "scope_sha256": "<approved enrollment scope digest>",
  "workflow_sha256": "<approved workflow digest>",
  "health": {"input":"50 -8","expect":"42"}
}
```

```sh
python3 -B -m examples.factory.release totals bind < target.json
```

Binding records the enrolled device and caller fingerprints and refuses to overwrite an existing target. The destination requires an explicit route with inline Python enabled. Use a new target for a new workflow or enrollment. Limit access to local policy changes to the maintainer. Pairing on its own grants no controller filesystem access.

Follow [promotion and rollback](FACTORY_HOWTOS.md#promote-and-roll-back-a-worker). Each call validates the signed evidence, exact artifact digest, approved pipeline, caller scope and worker bytes. The packet must change only `worker.py`. A health match and clear cleanup precede the atomic switch. A failed promotion leaves the current selection untouched. A confirmed failure on `check` causes a separate health probe before automatic rollback. An uncertain response leaves the selection unchanged. Query the destination by the reported job name. `invoke` takes only `input` and `expect`. Schedule `check` at the desired interval from the supervising agent.

## Extract aggregate metrics

For historical comparisons and alerts see [service targets](FACTORY_MATURITY.md#measure-service-targets). The paired client evaluates complete minute windows. `releases_paused` counts candidates paused at the traffic deadline.

The [metrics how-to](FACTORY_HOWTOS.md#export-factory-metrics) works without an OTLP destination. `factory.metrics` is a read-only action with no arguments. The response contains Unix time `observed_ms` and a flat `gauges` object with numeric values. It uses at most 32 recent jobs and 32 operations from the requesting enrollment. No caller, project, job, source or endpoint labels are exported. A service identity with no jobs of its own sees empty windows. It cannot scrape other agents by changing a query or header.

A collector can read `GET /a2c/metrics` with the same authorized bearer. This endpoint always requires a bearer, even on development loopback. Use HTTPS or a private loopback tunnel. The Prometheus text response prefixes each gauge with `useless_factory_` and carries the measurement time in `useless_factory_observed_ms`. For collectors outside the credential trust boundary, prefer the [textfile exporter](../examples/factory/metrics.py). It uses an atomic, private file replacement. Arrange read access through the same account and alert on stale file timestamps.

| Gauge names before the prefix | Meaning |
| --- | --- |
| `jobs_window`, `operations_window` | Recent sample sizes. State gauges such as `jobs_running`, `jobs_failed` and `operations_waiting` cover those windows. |
| `jobs_verified_clear`, `jobs_terminal`, `jobs_verified_percent` | Verified completions with clear cleanup, terminal outcomes and whole percent when the denominator exists. |
| `queue_p95_ms`, `execution_p95_ms` | Observed timing percentiles. Each also has `mean_ms` and `samples`. Missing timings are omitted. |
| `jobs_cleanup_pending`, `jobs_export_attention` | Cleanup is unknown or pending, or export is queued, partial or failed. |
| `jobs_retried`, `jobs_recovered` | Terminal jobs with retries and the subset that passed verification and cleanup. |
| `jobs_estimated_cost_micros`, `jobs_priced_jobs`, `jobs_unpriced_agent_jobs` | Known estimated USD millionths and pricing coverage. Missing cost is unknown. |
| `stage_verify_ms`, `stage_probe_ms` | Cumulative stage duration within the operation window. Also available for prepare, accept, recovery, rollback and invoke. |
| `schedules_blocked`, `probes_blocked` | Paused maintenance and health timers. Inspect the original caller's `factory.progress` history. |
| `services_last_active`, `services_last_blocked`, `services_last_stopped` | Count the latest reported status per program in each caller’s 32 most recent operations. A missing observation drops out of the window. Check `service-status` for a fresh result. |
| `canary_samples`, `canary_failures`, `canary_slow` | Active traffic windows. Slow samples are included in failures only once. |
| `daily_reserved_calls`, `daily_reserved_unpriced_calls`, `daily_reserved_cost_micros`, `daily_reserved_objectives` | Current UTC day reservations for programs with budgets. The estimated amount includes priced calls only. |
| `incidents_pending`, `incidents_blocked`, `incidents_repaired`, `incidents_repair_failed`, `incidents_restored`, `incidents_validating`, `incidents_superseded` | States of the eight most recent incident records per release. |
| `releases_configured`, `releases_canary`, `releases_failed`, `releases_rolled_back`, `releases_probe_overdue` | Current release selections across the visible scope. Probes count as overdue five seconds past their due time, including checks still running. |
| `mutations_killed`, `integration_passed`, `cache_hit`, `cache_stored`, `cache_bypassed` | Observed quality outcomes and build reuse in the job window. |

These gauges can decrease when older samples leave the window. Avoid treating them as monotonic counters or adding successive snapshots. For a longer history retain time-stamped measurements externally. For individual spans and events configure [OpenTelemetry](FACTORY_HOWTOS.md#follow-a-job-across-stages). Operator downloads use the console’s wider cross-caller window.

## Observe and validate

`factory.jobs` gives the caller up to 32 recent summaries and `analytics` for a nonempty window. `factory.monitor` gives the local operator a wider window across enrollments. The successful fraction uses finished jobs as the denominator and counts only verified jobs with clear cleanup. Interrupted and cancelled jobs remain in the denominator. Execution and queue durations use recorded timestamp pairs. Cost estimates cover configured per-call rates. Missing rates stay unpriced. Telemetry delivery has a separate status.

Use [the validation tracker](VALIDATION.md) for the scripted benchmark, independent onboarding, additional hosts and live runtime work. The local benchmark uses synthetic source, fixed proposed changes and two temporary services sharing one Docker engine. It measures the controller and verification paths. It cannot measure model quality or prove operation on separate hardware.
