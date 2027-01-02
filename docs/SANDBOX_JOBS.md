# Agent sandbox jobs

The resident agent and a paired caller can run the same typed tasks. Supply one request per unique job name. Useless OS handles the runtime, execution and cleanup. The public website only publishes instructions. Factory features are experimental in the latest release and on `main`.

## Run supplied code and tests

An operator preloads the required tools and enables only the intended languages in the [runtime configuration](OPENSHELL.md#prepare-the-device). The existing `inline_python` flag controls Python. The separate `inline_languages` list defaults to empty. Permit any subset of `["node","go","rust"]`. These switches allow arbitrary code in the selected sandbox. The image needs the corresponding offline compiler or interpreter. Readiness checks confirm configuration and access. The job must still prove that the code compiles, tests pass and output matches.

Send each resident request in its own turn.

```text
do factory.onboard sandbox {"language":"node","isolation":"container"}
do sandbox.run total-node {"language":"node","code":"const add=(a,b)=>a+b;module.exports=add;if(require.main===module) console.log(add(20,22))","tests":"require('node:test')('sum',()=>require('node:assert').equal(require('./worker')(2,3),5))","expect":"42","isolation":"container"}
do factory.status total-node
```

A paired client can use [the same device protocol](AGENT_HANDOFF.md) or pass the job JSON through stdin. Require the matching caller, isolation and backend. Submit only after `ready` is true with no blockers.

```sh
printf '%s\n' '{"language":"rust","code":"fn main(){println!(\"{}\",6*7)}","tests":"include!(\"worker.rs\"); #[test] fn check(){assert_eq!(6*7,42)}","expect":"42","isolation":"container"}' |
  python3 -B examples/factory/submit.py total-rust
```

| Input | Inside the sandbox | Optional tests |
| --- | --- | --- |
| `python` | `worker.py` with Python | `unittest` discovery |
| `language=node` and `code` | `worker.js` with Node.js | `test_worker.js` with the Node test runner |
| `language=go` and `code` | `worker.go` in package main | `worker_test.go` in the same package |
| `language=rust` and `code` | Standalone `worker.rs` | A separate test crate can include `worker.rs` |

Use `input` for stdin and `expect` for the expected stdout. A successful transport alone does not verify a result. Check `status=completed`, `verified=true`, output and `cleanup=clear`. Without an expected answer verification can be null. Failed tests stop the job before the worker runs. A timeout requires inspection of the original job.

## Test an approved project without an installation

Use `factory.onboard` with target `build` and options `{"test_only":true,"isolation":"container"}`. Use `factory.submit` with `test_only` set to true and a [pinned source](SOFTWARE_FACTORY.md). Include the approved repository, full revision, selected backend, builder and optional subdirectory or archive digest. Omit `task` and `expect`. The paired client can fill in the selected backend.

The job prepares the approved archive and dependencies, then runs the project's test target without installing or invoking a worker. It needs build and test permission. Python discovers unit tests even for a library without `worker.py`. Node runs `test_worker.js` when present as well as standard Node test discovery. Rust and Go use offline tests. Make runs the project's `test` target, whose own recipe defines success. No worker executable is required. Inspect `source_sha256`, `tests`, `test_only=true`, `output=passed` and verified cleanup. A successful test target is evidence for the selected tests only.

## Reuse a workspace intentionally

Jobs start fresh by default. Only enable `"sessions":true` for a reviewed Docker-family profile. The device uses a fixed one-CPU, 512 MiB memory, 128 MiB workspace and 96-process limit. Time and use budgets are additional limits. OpenShell has no compatible lease in this adapter. A caller cannot opt itself in.

Use `factory.onboard sandbox` with `session=true` and the desired language and isolation. Require readiness, then send an inline job with a `session` object containing `ttl_seconds` from 10 to 900 and `max_runs` from 2 to 8. For example, send each of the following separately after the previous check succeeds.

```text
do factory.onboard sandbox {"session":true,"isolation":"container"}
do sandbox.run store {"python":"open('answer.txt','w').write('42');print('saved')","expect":"saved","session":{"ttl_seconds":120,"max_runs":2},"isolation":"container"}
do factory.status store
```

For the next job, use a fresh target, the same caller and isolation, `python` set to `print(open('answer.txt').read())` and `expect` set to `"42"`. In `session` send only `id` from the previous result's `session.id`. Check the deadline and remaining uses. Workspace files and processes can carry over. Only reuse it for work with the same trust level. Never put secrets in a workspace.

The intermediate job reports `cleanup=retained`. This is intentional state, never proof of cleanup. The final use, failure or output mismatch closes the session. For early close, call `factory.cancel` with a retained job name and text `session` or run `python3 -B examples/factory/submit.py store --close-session`. The engine enforces expiry even without a connected client. The device supervisor or next inline job reconciles expired records. Check `factory.status` for `cleanup=clear`.

## Select an eligible runtime

Use `isolation` to require one backend. When multiple routes are acceptable, send an ordered `candidates` list to `factory.onboard` instead. List only boundaries the caller approves. The caller may set minimum device RAM and available disk in MiB. These checks inspect capacity at that instant and reserve no resources.

```text
do factory.onboard sandbox {"candidates":["microvm","gvisor","container"],"min_ram_mib":1024,"min_free_mib":512,"language":"node"}
```

Inspect `checked` and require `ready=true`, no missing actions and no blockers. Send the returned exact `isolation` with the real job. The paired submit client performs this selection when its input includes `candidates`. A fixed project backend must match. A pinned program already defines its own route. An explicit requirement cannot be combined with alternatives. If none qualifies, stop. Never substitute native execution.

## Recover from infrastructure failure

A fresh job may retry provisioning once for a transient engine or gateway outage, provisioning failure or missing sandbox. Useless OS checks removal of any prior container before creating a different one. It keeps the caller, job name, policy, backend and runtime configuration fixed. A failed test, lost worker reply, session attachment or permission denial cannot start another execution through this retry path.

Inspect `provision_retries` and `steps` in `factory.status`. The cleanup path retries transient lookup and deletion errors within a fixed limit. For an interrupted reply reconnect by the original name. If cleanup remains pending, request `factory.cancel` for that job. Do not release a result as clean until removal is confirmed.

## Compare recent jobs

From an enrolled client, run the read-only comparison below. It returns `window` and `runtimes` without job names or outputs. An empty history returns an empty group map. Missing distributions stay `null`.

```sh
python3 -B examples/factory/submit.py --runtime-history
```

Resident agents request `factory.jobs` without arguments. Under `analytics.runtimes` compare at most 32 caller-visible jobs grouped by backend. Each group reports its job count, verified results with clear cleanup and execution times in milliseconds. Only records with both start and finish times contribute to duration. Compare similar workloads under the same conditions.

When a disposable Docker-family sandbox has private cgroup counters, the device samples CPU time in microseconds and peak memory in bytes before removal. Resource observations are per sandbox, so a workflow with several boxes may have multiple observations. Session reuse, unsupported backends and missing kernel counters do not contribute samples. The numbers include preparation and test overhead. They are diagnostics and cannot certify isolation or attribute resource consumption to a single line of code.

Each distribution includes `samples`, `mean` and `p95`. A missing measurement is unknown. `factory.metrics` and the authenticated Prometheus endpoint expose the same bounded numbers. For example, compare `sandbox_docker_execution_ms_p95` and `sandbox_docker_memory_peak_bytes_p95` with their sample counts. No caller, project or worker output appears as a label.

## Reproduce the local checks

Use the [toolchain image](FACTORY_HOWTOS.md#build-a-project-offline) on an authorized Docker development device. The test uses disposable registrations and local source archives. It simulates a lost provisioning acknowledgement on the test device only.

```sh
cargo build --locked
python3 -B scripts/sandbox_smoke.py --image useless-tools:local
```

This test does not qualify live OpenShell, Kata, gVisor, other machines or Raspberry Pi hardware.
