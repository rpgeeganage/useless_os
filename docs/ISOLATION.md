# Where does an agent’s code run?

The agent declares what a job needs. Useless OS checks the caller, hardware limits and approved runtime profiles, then runs the work in a disposable environment. An unavailable requirement stops the job.

## Choose a boundary

| Requirement | Backend | Choose it for | What to verify |
| --- | --- | --- | --- |
| managed | Device default | A job that can use any approved default. | Check the returned backend. The default can change between jobs. |
| container | Docker | Offline builds on a machine with a local engine. | Containers share the engine host’s kernel. Verify resource and network restrictions. |
| gateway | OpenShell | Sending work to an approved gateway, including from a small device. | Check the destination, compute driver, data policy and egress rules there. |
| gvisor | gVisor | Offline work on a Linux Docker engine with runsc registered. | Confirm the approved runsc installation and inspect a real job. Live validation is pending. |
| microvm | Kata | Work requiring a separately booted guest on an eligible host. | Verify the VM independently. Runtime registration alone cannot prove a guest booted. |

## Ask before running

A resident agent sends each line as a separate turn. First request `factory.onboard` with the task as target. Only submit on `ready: true` with the expected backend. Keep the same requirement on the job.

```text
do factory.onboard sandbox {"isolation":"container"}
do sandbox.run check-box {"isolation":"container","python":"print(6 * 7)","expect":"42"}
do factory.status check-box
```

A paired agent can use the same typed calls over A2C. Supply a verified profile and run these from a reviewed checkout. The first command checks access. The second submits one fixed example and checks the result.

```sh
python3 -B -m examples.factory.onboard first-run --isolation container
python3 -B -m examples.factory.onboard first-run --isolation container --demo check-box
```

Use a fresh name for each new job. After a disconnect, poll the same name. Require `completed`, the requested `isolation`, matching `backend`, `verified: true` and `cleanup: clear`. A successful example covers that program only.

## How routing works

For a runtime-only check, send `do factory.onboard runtime {"isolation":"container"}`. It returns eligibility, parallel and queue limits, Python opt-ins and model mode. The [console probe](GUIDE.md#monitor-the-factory) uses this check for an explicit route under the operator’s permissions. A paired or resident agent still checks its own task before submission.

- The top-level `isolation` field applies to `sandbox.run`, `factory.prepare`, `factory.submit`, `factory.solve`, `factory.execute` and `factory.event`. Omitting it selects `managed`. Project sources and workflow pipelines must agree with the selected backend. Existing manual environment operations use the device default. The issue, incident and isolation clients accept `--isolation`. Select it before intake. Changing the requirement on redelivery cannot create a second job for the same incident.
- An authorized maintainer prepares [runtime profiles](OPENSHELL.md#prepare-the-device) outside caller workspaces. The default lives in `factory/runtime.json`. Explicit requirements use that profile if it matches, otherwise the device looks for `factory/runtimes/docker.json`, `factory/runtimes/openshell.json`, `factory/runtimes/gvisor.json` or `factory/runtimes/kata.json`. Each file uses the same schema with its own image, source approvals and opt-ins.
- A missing, malformed, ineligible or mismatched route cannot select a weaker alternative or run on the host. A malformed default blocks routing until repaired. Device policy and [capacity limits](FEATURES.md) still apply. Readiness cannot reserve a slot, test every toolchain or establish trust in a provider.
- Each new job records the route. Reusing a name with a different requirement is a conflict. A saved repair resumes with its original requirement. Check status and cleanup before changing profiles.

## What isolation means here

Useless OS runs on Linux. It has no microkernel. Docker, gVisor, an OpenShell gateway and a Kata guest have different trust boundaries. The device owner controls runtime access and policy. Workspaces scope caller data. There is no guarantee of hostile tenant isolation.

Run the [two-job isolation check](FACTORY_HOWTOS.md#check-sandbox-isolation) with the selected route. A clean marker, non-root identity and absent daemon socket measure specific properties. Inspect actual gateway policy or VM lifecycle separately. Follow the [validation tracker](VALIDATION.md) for evidence and remaining tests.

## Direct Firecracker evaluation

Keep the Kata adapter for now. A direct Firecracker backend is a design option. Useless OS does not ship or select it. A Kata runtime name cannot identify the hypervisor in use.

A prototype would need Linux KVM access and maintained guest kernels and root filesystems per architecture. See the [Firecracker setup guide](https://github.com/firecracker-microvm/firecracker/blob/main/docs/getting-started.md). Keep privileged setup in a separate local service with a constrained [jailer](https://github.com/firecracker-microvm/firecracker/blob/main/docs/jailer.md). Use a small guest worker over [vsock](https://github.com/firecracker-microvm/firecracker/blob/main/docs/vsock.md) with bounded requests for file transfer and execution.

Use the existing engine operations for readiness, creation, inspection, upload, execution and removal. Persist the guest identity before boot. Reconcile orphan processes, scratch disks and sockets after cancellation, crashes and restarts. Deny host mounts and network access by default.

Revisit only after a live Kata baseline. Compare identical work on the same hardware for cold start, peak memory, throughput, failed starts and cleanup after interruption. Require equivalent build, evidence and recovery checks, independent guest verification and a measurable benefit that justifies a second guest maintenance path.
