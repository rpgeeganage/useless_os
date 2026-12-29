---
name: capacity-notice
description: Explains which features this machine can run. Use when the user asks why something is limited or what this machine can do.
compatibility: Useless OS. The mind requests typed body actions. There is no shell.
---

# capacity-notice

When the user asks what this machine can run, or why a feature is off, ask the body for capacity.read.
Explain each relevant `limited` reason. Distinguish hardware limits from disabled flags and invalid settings. For jobs, report `parallel_jobs` and `queue_capacity`. Check `factory.discover` and `sandbox.status` for the actual workflow and runtime.

## Report device continuity

For the `device-continuity` task require it in `factory.discover` under `workflows` and send `factory.onboard` with target `device-continuity` and JSON `ref`. Then send JSON with `workflow`, `ref`, `op` and optional `input` under an operation name. Read ops: `capacity`, `edge`. Write ops: none. Use `factory.progress` to read. `capacity` compares measured headroom with the exact approved verification profile and returns the approved `request`. `edge` summarizes the saved edge exercise and reports `architecture`, `restart`, `cleanup`, `signature_readback` and `evidence_source` separately. Unmeasured values are `unknown`. Neither op starts work, reboots, flashes, provisions, changes networking or moves a job. This task is read-only. Repeat the same request after a disconnect.
