---
name: factory-observability
description: Diagnose job stalls, failed checks, queue delays, estimated costs or missing OpenTelemetry exports without exposing source or raw job output.
---

# Inspect factory activity

For aggregate [metrics extraction](../../docs/FACTORY_OPERATIONS.md#extract-aggregate-metrics) call `factory.metrics` without arguments. Use `python3 -B -m examples.factory.metrics` for JSON or `--format prometheus --output useless_metrics.prom` for a private textfile. Check `observed_ms`, `jobs_window` and `operations_window` before comparing snapshots. Treat missing measurements as unknown. Keep credentials out of dashboards. Use `factory.progress` to correlate a spike with a program and its job timeline under the original caller.

Use the same enrollment as the job. Query `factory.jobs` to find recent targets. Request `factory.status` with the exact target and a new call ID for each poll. Use `python3 -B examples/factory/submit.py "${JOB:?Set JOB}" --summary` to return the selected lifecycle fields without printing the raw report.

Use `attention` in `factory.jobs` to separate execution, cleanup and recovery from export problems. For `export_queued` let the service retry. For `check_export` report a partial or failed export and preserve the original job. Never replay work to deliver telemetry. Check an explicit route with `factory.onboard` targeting `runtime` and the recorded isolation.

Distinguish queue time from execution. Group steps by attempt. Identify the first failed stage and whether a later attempt succeeded. Report agent calls and the optional flat cost estimate in millionths of a US dollar. Omitted cost is unknown. A queued or missing telemetry export says nothing about verification.

Only a local operator agent with `factory.monitor` can inspect the device queue and `telemetry_pending` across callers. If exports accumulate, check [delivery settings](../../docs/FACTORY_WORKFLOWS.md#export-telemetry). Do not resend jobs to fix telemetry. Return a minimal status with no credentials, private inputs, raw errors, prompts or output. For interrupted work follow [job recovery](../software-factory/SKILL.md).

Use `analytics` on a nonempty `factory.jobs` response for the caller’s recent window. Report verified and clean jobs over finished jobs, queue and execution p95, failures by stage, recoveries, pending cleanup, export issues and unpriced calls. Never turn missing estimates into zero cost. For pooled jobs consult the [controller journal](../../docs/FACTORY_OPERATIONS.md#schedule-across-devices) for the original profile and inspect only that enrollment.

For inline jobs read `language`. With `test_only=true` expect tests without installation or worker execution. Distinguish a provisioning retry before execution from an agent retry. Treat `cleanup=retained` as an intentionally open session. Only report removal after the original caller sees `cleanup=clear`. Never request cleanup merely to inspect a session.

Compare similar workloads in `factory.jobs` under `analytics.runtimes` for up to 32 recent jobs. Include sample count, mean and p95 per timed job for execution and per measured disposable sandbox for CPU time and peak memory. Missing counters are unknown. With `factory.metrics` report `objectives_accepted` over `objectives_finished`. Omit unavailable unit costs. Use `python3 -B examples/factory/submit.py --runtime-history` for numeric runtime comparisons without job names.

For service targets check `factory.onboard` with `targets`. Read `factory.metrics` under the original identity once per minute. Inspect `releases_paused`, `schedules_blocked` and queue percentiles. Count each minute once. Treat missing or stale data as unknown. Report breaches separately. A paired client can run `python3 -B -m examples.factory.health sample --targets targets.json` for local history and alerts.
