---
name: check-isolation
description: Inspect stored host evidence without probing the device, or run two authorized disposable sandbox checks for non-root identity, temporary files and cleanup.
---

# Probe the selected runtime

For existing run records use [workflow readiness](../factory-preflight/SKILL.md#typed-workflows) and [host-evidence](#inspect-stored-host-evidence). Stop after readback. The two-job probe below needs a separate request.

Require authorization to run test code and a [paired caller](../factory-preflight/SKILL.md) with `sandbox.run` and `inline_python` enabled. Check `factory.onboard` for `isolation`. Use the default or append the requested `--isolation container`, `--isolation gateway` or `--isolation microvm` to both commands. No host shell, local Docker client or operator access is needed for the paired probe.

```sh
python3 -B -m examples.factory.onboard isolation
python3 -B -m examples.factory.isolation
```

The probe chooses fresh job names, checks a non-root identity, a missing daemon socket and an initially absent temporary marker. Both jobs write the same marker path in separate sandboxes. Docker, gVisor and Kata additionally check active network interfaces and IPv4 routes. Require both verified results and clear cleanup. Keep the returned job names for follow-up. On failure inspect those jobs and stop. Do not switch runtimes or run the code natively.

Report only the properties actually checked. Inspect gateway policy and VM isolation separately where applicable. The [maintainer test](../../scripts/isolation_smoke.py) uses a disposable device and also checks an inherited environment sentinel.

## Inspect stored host evidence

Use the `host-evidence` task with actions `factory.discover`, `factory.onboard`, `factory.progress` through `python3 -B -m examples.factory.native`. `status` reads a stored run and image inventory. An inspector sees `evidence` as `simulated`, `format_validated`, `observed` or `blocked`, with `missing` evidence and the next owner step. A regular caller sees only `ready`. Nothing on the host is probed or changed.

Read ops: `status`. Write ops: none. This task is read-only. Repeat the same request after a disconnect. See the [how-to](../../docs/FACTORY_HOWTOS.md#inspect-stored-host-evidence).
