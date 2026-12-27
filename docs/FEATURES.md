# Hardware and feature flags

[Home](../README.md) · [Factory workflows](FACTORY_WORKFLOWS.md) · [Console](GUIDE.md#7-read-the-capacity-notice) · [Policy](POLICY.md)

Useless OS uses the same scheduler and agent interface on small boards, development containers and larger Debian hosts. Profiles still determine which drivers, model files and signed permissions ship in an image. More hardware increases eligibility and concurrency. It grants no extra permissions. The [non-commercial license](../LICENSE) applies at every size.

## What the agent sees

Agents can [request an isolation boundary](ISOLATION.md) per job. `factory.onboard` checks the outer device policy and the selected profile. Explicit requests cannot enable features disabled on the device.

Use `GET /a2c/tools` with the intended credential. Ask `capacity.read` for `tier`, `limited` reasons, `configuration_valid`, `parallel_jobs` and `queue_capacity`. Ask `factory.discover` which pipelines are configured. Use `factory.negotiate` for the readiness and budget of a [device program](FACTORY_AUTONOMY.md). Probe `sandbox.status` before starting work. A job needs an available runtime as well as a slot. The console shows the same limits in **Factory** and a full breakdown in **Features → Hardware capacity and feature flags**.

On Linux the device uses available CPUs, total RAM and free bytes on the device state filesystem. It clamps CPU and memory to visible quotas under conventional cgroup v1 or v2 mounts, including visible ancestors. Fractional CPU quotas round down with a minimum of one. Hidden limits and remote gateway load are outside this measurement. It measures again during admission and execution. The last saved snapshot is diagnostic only.

| Effective tier | Selection | Default maximum running jobs |
| --- | --- | --- |
| Survival | Less than 2 GiB RAM | One with a configured remote OpenShell gateway from 512 MiB RAM |
| Compact | At least 2 GiB, with under 6 GiB RAM or fewer than 2 CPUs | One |
| Full | At least 6 GiB RAM and 2 CPUs, below any large threshold | One |
| Large | At least 8 GiB RAM, 4 CPUs and 2 GiB free | Two to four |

Below 512 MiB RAM or 256 MiB free, new managed work pauses. Local Docker needs at least 2 GiB RAM. [Kata](OPENSHELL.md#kata-microvms) requires the large tier. These are admission thresholds. They cannot guarantee that the installed model, build image, virtual machine or toolchain fits. A remote gateway is useful when the board only coordinates work. Physical Raspberry Pi validation remains pending.

Large devices get one worker per two CPUs, four GiB RAM and one GiB free, taking the smallest whole count up to four. For example, eight CPUs, 16 GiB RAM and 6 GiB free allow four simultaneous jobs and 16 total queued or running. The smaller tiers admit four total jobs by default. Each enrollment can hold one development job and one verified replay concurrently, within device capacity. A one-slot device queues the second job. [Per-program limits](FACTORY_CONTINUITY.md#set-budgets) can restrict admission further. Manual lifecycle mutations and orphan recovery require exclusive device access. Higher worker slots drain after a reduction. Queue waiting is limited to ten minutes. Back off on `factory_queue_full`.

## Reduce optional features

Place an optional `features.json` in the device state root, outside caller workspaces. Keep it writable only by the device maintainer. Replace it atomically. This example allows up to two jobs, keeps the local reports and disables publication and telemetry.

```json
{"disabled":["factory-publish","factory-telemetry"],"max_parallel_jobs":2}
```

The default is `{}`. Omit the file to restore automatic selection. `max_parallel_jobs` must be an integer from 1 through 4. A larger setting cannot exceed the hardware limit. Core features such as authentication are ineligible for disabling. An unknown field, invalid flag, malformed file or file over 8 KiB pauses optional features. Inspect `configuration_valid`, correct the file and rediscover. No restart is necessary. Revocation takes effect at execution checkpoints. Commands already in progress may finish.

| Flag to disable | Effect |
| --- | --- |
| `factory-jobs` | Block new managed jobs, project preparation, sandbox creation, managed builds, tests and retained project execution |
| `factory-workflows` | Block objectives, memory, maintenance, rollouts, workflow submissions, interrupted verification recovery and event diagnosis |
| `factory-generation` | Block `factory.solve` and workflow planner, builder and reviewer calls. A pipeline without required model steps can still verify supplied files. |
| `factory-events` | Block incident intake |
| `factory-publish` | Block Git branches and draft pull requests |
| `factory-telemetry` | Keep local job history and suppress OTLP delivery. Control pull access separately with `factory.metrics` in the action policy |
| `factory-parallel` | Limit the device to one running job |
| `factory-gvisor` | Block work on the gVisor route. As with Docker, the device needs at least 2 GiB RAM. |
| `factory-kata` | Block work on the Kata backend |
| `deployments` | Block deployment and restart of local services, plus worker rollouts |

The [catalog](../src/capacity.rs) also covers optional desktop, network and model tools. Status, cancellation, sandbox removal and stopping services remain available subject to policy. Settings cannot install a runtime, bypass source approval, start a model or configure publishing. Opt in to each [workflow integration](FACTORY_WORKFLOWS.md#connect-specialists) on the device.

Never copy `capacity.stub` from a test home to a deployed device. It replaces live measurements for fixtures.
