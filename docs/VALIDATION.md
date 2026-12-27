# Live and physical validation

A working adapter is only the first step. These checks track where an agent has actually completed a job, what was measured and what still needs a real device or service. Each result applies only to the stated environment.

## Onboarding and reliability

| Check | Status | Checked | What must pass | Evidence |
| --- | --- | --- | --- | --- |
| Fresh client on local Docker | Passed | 2026-12-26 | Request one approval, detect missing setup, run the fixed job, reconnect and read the saved result. | [Scripted first run](validation/docker.json) |
| Agent view handoff | Passed | 2026-12-27 | Scripted checks preserve access-only mode, match device tasks and verify supplied code against its own expected output on local Docker. | [Agent view checks](validation/agent-view.md) |
| Independent onboarding | Pending | — | Three independent agents start from the public guide on clean clients. Record time to verified output, approvals, retries and any coaching. | — |
| Independent project | Pending | — | A new caller uses an approved project outside the examples, checks a repair and verifies signed evidence with a pinned key. | — |
| Concurrent agents | Partial | 2026-12-27 | Exercise queue limits, denial across callers, cancellation, restart and cleanup under sustained mixed workloads. A six-job burst used two services on one host. | [Controller restart](validation/controller.json) |
| Scripted onboarding repeats | Passed | 2026-12-27 | Pair three fresh local clients separately, verify each answer and reconnect. The fixture supplies approval. | [Three scripted runs](validation/repeated.json) |
| Software change fixtures | Passed | 2026-12-27 | Inspect four temporary Python repositories. Block the original regression and low coverage. Verify a bug fix, feature, migration and regression against separate cases. | [Local changes](validation/controller.json) |
| On-demand worker delivery | Passed | 2026-12-27 | On one local engine, activate two signed workers through separate paired services, invoke, roll back and check health. | [Local delivery](validation/controller.json) |
| Factory programs on local Docker | Passed | 2026-12-27 | Activate and invoke five builder contracts. Reject a partial two-repository change. Recover a rollout, verify a fallback and run maintenance. | [Program trial](validation/programs.json) |
| Continuous delivery on local Docker | Passed | 2026-12-27 | Carry compatible edits across revisions, serve during a build, reject a stale switch, restore a previous source, recover from a failed canary and verify the authorized repair. | [Local continuity](validation/continuity.json) |
| Stateful program API on local Docker | Passed | 2026-12-27 | Verify signed record restore, reject tampering, count a repeated POST once, verify pause and rollback on low traffic and reverse a failed migration. | [Service exercise](validation/continuity.json) |
| Application starters on local Docker | Passed | 2026-12-27 | Run four templates, invoke a scheduled batch, prune expired snapshots, update a pinned wheel and block an unavailable dependency. | [Starter and maintenance trial](validation/continuity.json) |
| Application lifecycle on local Docker | Passed | 2026-12-27 | Create a counter, verify and deploy it, check targets, cancel active work, run a scheduled restore drill and reverify a signed transfer between disposable homes on one host. | [Application exercise](validation/applications.json) |
| Service database selection | Passed | 2026-12-27 | On a single Docker host exercise SQLite, PostgreSQL and MySQL with the same service. Check stored requests, receipt recovery, a rejected migration, rollback and signed record restoration. | [Database exercise](validation/applications.json) |
| Team database operations | Pending | — | Validate managed TLS endpoints, credential rotation, disrupted commits, backup retention, recovery under network loss and performance with real traffic. | — |
| Independent service recovery | Pending | — | Run a real approved service across restarts. Measure availability, state integrity, cost per change and recovery from an incident under normal traffic. | — |
| Shared build transport | Partial | 2026-12-27 | Two local identities verified a Make worker and rejected a corrupt copy. Repeat on separate machines with a shared volume and quotas. | [Program trial](validation/programs.json) |
| Independent device pool | Pending | — | Schedule across different hosts. Verify reservations, identity rotation, outage handling, recovery and delivery with a separate destination engine. | — |
| Recovery after interruption | Partial | 2026-12-26 | Interrupt verification, restart the device and resume once within the original budget. Check for orphan environments after reboot. | [Local process recovery](validation/docker.json) |

## Runtime coverage

| Check | Status | Checked | What must pass | Evidence |
| --- | --- | --- | --- | --- |
| Local Docker on Apple silicon | Passed | 2026-12-27 | Complete all six stages. Inspect and verify five builders, signed repair, failure handling and cleanup in Linux containers. | [Full suite](validation/repeated.json) |
| Debian on x86-64 | Pending | — | Run the full suite on a clean Linux engine. Check offline builds, image availability, resource limits and removal. | — |
| Debian on ARM64 | Pending | — | Run native workers on a second Linux host. Record architecture, peak memory, cold start and cleanup. | — |
| Development container | Pending | — | Test under CPU, memory and storage quotas. Confirm the feature tier, queue limits and refusal when the engine is unavailable. | — |
| Cloud VM | Pending | — | Provision a test VM, check remote access, rotate identity, reboot and verify durable jobs and teardown. | — |
| OpenShell gateway | Partial | — | Run the full suite on a live gateway. Inspect compute placement, data access, egress policy, disconnection and remote removal. | [Earlier Python and Make trial](CURRENT_STATUS.md) |
| gVisor runtime | Pending | — | Verify runsc on Linux, run all builders and isolation probes, check cleanup and test refusal after runtime removal. | — |
| Kata microVM | Pending | — | Complete the full suite on an eligible host. Independently observe guest creation and teardown, distinguish kernel boundaries and verify refusal without Kata. | — |

## Live integrations

| Check | Status | Checked | What must pass | Evidence |
| --- | --- | --- | --- | --- |
| Metrics collection | Partial | 2026-12-27 | Check scoped snapshots, credential rejection and private textfile export locally. Repeat collection on the intended monitoring host and alert on stale samples. | [Metric definitions](FACTORY_OPERATIONS.md) |
| Local model and A2A peers | Partial | — | Repeat on an independent project with distinct planner, builder and reviewer processes. Report failed attempts, quality and cost. | [Local refund trial](CURRENT_STATUS.md) |
| Remote inference | Pending | — | With an approved provider and budget, verify input disclosure, timeout handling, rate limits and a tested result. | — |
| GitHub issue to draft | Pending | — | Only with explicit publication approval, use a designated test repository and real issue. Confirm one draft, matching patch and no duplicates on retry. | — |
| Incident source | Pending | — | Replay an authorized test alert through the actual monitor, deduplicate it and produce a verified proposal without publication. | — |
| OpenTelemetry Collector | Partial | — | Correlate logs, metrics and traces on a separate collector. Interrupt export, restart, check retry and inspect redaction. | [Local collector trial](CURRENT_STATUS.md) |
| OpenClaw Gateway | Pending | — | Discover only authorized MCP tools. Read a test log, write a report, read it back and check the trace for unintended actions. | — |

## Physical hardware

| Check | Status | Checked | What must pass | Evidence |
| --- | --- | --- | --- | --- |
| Raspberry Pi boot and pairing | Pending | — | On a physical ARM64 Pi record the model, RAM, image and storage. Verify cold boot, networking, capacity detection and a new named client. | — |
| Raspberry Pi under load | Pending | — | Check native and offloaded work separately. Measure memory, throttling and storage pressure, then verify refusal or a clean result at each limit. | — |
| Raspberry Pi recovery | Pending | — | On disposable storage, test network loss and controlled restart during work. Confirm saved state, safe recovery and no duplicate effects. | — |
| Small x86 computer | Pending | — | Boot the intended image on bare metal. Verify storage, networking, constrained features, a sandbox job and a second boot. | — |

## Run the suite

An authorized maintainer agent can use a disposable test device. Build the reviewed image once or use a preloaded equivalent. Keep test state, credentials and production work separate. The suite creates temporary identities, approves a fixture and runs real disposable jobs. It uses local fixtures for external publication.

```sh
cargo build --locked --bin useless --example verify_factory
docker build --target toolchains -t useless-tools:local examples/factory
python3 -B scripts/runtime_conformance.py --backend docker --image useless-tools:local --suite full
```

Use `--suite first-run` for pairing and reconnect, `--suite standard` to add isolation, failure, lifecycle, repair, recovery and evidence, or `--suite full` to inspect, build and verify Rust, Go, Node.js, Make and Python too. Require exit zero and all stages passed. The runner stops at the first failure. A successful run never attests a VM. Keep verbose diagnostics private.

Use `--trials 3` for fresh scripted enrollments. The [local benchmark](../scripts/factory_benchmark.py) also starts two temporary services and exercises distinct repositories, a rejected change, coverage, a reviewed fixture wheel, queue restart and signed delivery. The applications and proposals are synthetic. Run with assertions enabled.

```sh
python3 -B scripts/factory_benchmark.py --backend docker --image useless-tools:local --burst 6
```

For an approved future trial, first prepare [gVisor, Kata or OpenShell](OPENSHELL.md#prepare-the-device) and make the full toolchain image available on that engine. Select only the intended backend.

```sh
python3 -B scripts/runtime_conformance.py --backend gvisor --image useless-tools:local --suite full
python3 -B scripts/runtime_conformance.py --backend kata --image useless-tools:local --suite full
python3 -B scripts/runtime_conformance.py --backend openshell --gateway "${GATEWAY:?Set GATEWAY}" --image useless-tools:local --suite full
```

Follow the [independent onboarding protocol and recording template](validation/independent-onboarding.md) for three unfamiliar agents. Use [the public first job](FACTORY_HOWTOS.md#verify-your-first-job) without fixture approval. For the [GitHub trial](FACTORY_HOWTOS.md#turn-an-issue-into-a-draft), stay with local fixtures unless the destination and live write are separately authorized. See [isolation limits](ISOLATION.md) before interpreting results.

For the program and metrics trial, run `python3 -B scripts/controller_smoke.py --backend docker --image useless-factory-check:toolchains --report target/programs.json`. Review the resulting record before replacing [the local report](validation/programs.json). Only the complete local Docker suite writes that report.

## Record a result

Edit this file in the main repository. Use Pending for an unrun check, In progress for active work, Blocked for missing prerequisites, Failed for a failed check, Partial for narrower evidence and Passed only when every stated criterion holds. Use the UTC day in YYYY-MM-DD format. A dash means no date was recorded for a previous partial trial or no test has run.

For a result, link a reviewed local Markdown or JSON report in Evidence. Record the environment, steps, observed outcome, limitations and cleanup. Redact identifiers, secrets, private source, raw payloads and sensitive logs. Preserve prior evidence when repeating a check. The [Docker report](validation/docker.json) contains only stage outcomes and timings. The local first run uses scripted approval. The [repeat run](validation/repeated.json) inspected all five builders using the toolchain image. In a separate negative check a Python-only image reported missing Cargo, rustc and cc before any project build. Cleanup was clear.

Run `python3 -B scripts/check_docs.py` and `python3 -B -m unittest discover -s tests -p test_validation.py`. Publish the product change first. Follow the website’s [refresh procedure](https://github.com/useless-os/useless-os.github.io/blob/main/README.md#refresh-validation-results-and-isolation-guidance), then rebuild, test and publish the site. The [public tracker](https://useless-os.github.io/validation/) and [agent-readable checks](https://useless-os.github.io/validation/checks.json) are generated from these tables. They are snapshots, with no public write access.
