# Debian agent API

[Useless OS](../README.md) gives an agent a computer through typed capabilities. The agent chooses a capability such as `storage.files` or `system.health`. It does not choose Debian commands.

## Current promise

The first supported target is the Debian appliance and Debian-based Linux containers. The same A2C discovery response also reports the target scope, platform, distribution, architecture and support level.

The A2A agent card and ACP initialization give a conservative preview in `useless.direct_actions`. The list omits local-only actions and additional grants. Installed skills describe workflows. Neither list grants permission. Use `useless.tools_path` to find the direct tools endpoint.

Call `GET /a2c/tools` with the intended caller’s credentials before using the device. The response includes

- `capability_contract`, which is currently `1.0`
- `target.scope`, such as `container` or `host`
- `target.platform`, `target.distribution` and `target.architecture`
- `isolation.workspace` and `isolation.per_agent_sandbox` for the workspace and execution boundary
- `capabilities`, which contain status, effect, backend and limitations
- `tools`, which contain the policy-approved action names and their canonical capability

Example shape:

```json
{
  "capability_contract": "1.0",
  "isolation": {
    "workspace": "named_caller",
    "per_agent_sandbox": false
  },
  "target": {
    "scope": "container",
    "platform": "linux",
    "distribution": "debian",
    "architecture": "x86_64",
    "support": "primary",
    "backend": "debian"
  },
  "capabilities": [
    {
      "name": "storage.files",
      "status": "available",
      "effect": "read_write",
      "actions": ["file.read", "file.write"],
      "backend": "workspace",
      "limitation": "Paths remain confined to the caller workspace."
    }
  ]
}
```

## Canonical capabilities

| Capability | Purpose | Current Debian actions |
| --- | --- | --- |
| `storage.files` | Read, write and inspect workspace files | `file.*`, `dir.*` |
| `runtime.processes` | Inspect visible processes | `proc.list` |
| `runtime.services` | Inspect managed services | `svc.list`, `svc.status` |
| `runtime.logs` | Read audit and machine logs | `log.read`, `sys.log` |
| `system.health` | Read health, time, disk and capacity facts | `health.read`, `time.read`, `disk.read`, `capacity.read` |
| `network.status` | Inspect interfaces, route state and connections | `net.status`, `net.conn` |
| `packages.debian` | Search or install Debian-family packages | `pkg.search`, `pkg.install` |
| `agent.factory` | [Define roles and build, test and run workers](SOFTWARE_FACTORY.md) | `factory.metrics`, `factory.negotiate`, `factory.objective`, `factory.progress`, `factory.memory`, `factory.schedule`, `factory.rollout`, `factory.onboard`, `factory.discover`, `factory.execute`, `factory.resume`, `factory.event`, `factory.artifacts`, `factory.publish`, `factory.solve`, `factory.prepare`, `factory.submit`, `factory.status`, `factory.jobs`, `factory.cancel`, `factory.plan`, `factory.build`, `factory.test`, `factory.install`, `factory.list`, `factory.run`, `factory.remove` |
| `agent.sandbox` | [Manage Docker, OpenShell, gVisor or Kata sandboxes](OPENSHELL.md) | `sandbox.run`, `sandbox.status`, `sandbox.create`, `sandbox.remove` |
| `agent.deployments` | Launch and supervise staged agent or local service runtimes | `agent.deploy`, `agent.list`, `agent.status`, `agent.stop`, `agent.restart`, `agent.remove`, `agent.logs` |
| `jobs` | Submit and inspect durable work | `job.*` |

The action names remain available for compatibility. The canonical capability names are the contract that new agents should use in their reasoning and skill instructions.

This table maps the action vocabulary. Check the returned `actions` array before making a request. For example, the [deployment lifecycle](AGENT_DEPLOYMENT.md) is available to a permitted local operator. The current A2C caller filter excludes `agent.*`, package actions and machine log reads. A capability can appear with an empty list.

## Scope rule

For [scoped aggregate metrics](FACTORY_HOWTOS.md#export-factory-metrics), call `factory.metrics` without arguments or use `GET /a2c/metrics` with the same named bearer for Prometheus text. The endpoint requires a bearer even on a local development home.

For a [managed program](FACTORY_AUTONOMY.md), ask `factory.negotiate` about the target, pass the returned identity to `factory.objective` and poll `factory.progress`. Releases, history, decisions and schedules belong to the original caller.

When `capacity.read` is available, `target.capacity` describes the tier and [job limits](FEATURES.md). Inspect `attention` on `factory.jobs` for cleanup, recovery and export issues. Use [`factory.onboard`](SOFTWARE_FACTORY.md#check-one-task) for one task and selected runtime. Use `factory.discover` for device workflows. Request a [verified change](FACTORY_WORKFLOWS.md#call-the-device) with `factory.execute` or a diagnosis with `factory.event`. Read `factory.artifacts` with the submitting enrollment. Only use `factory.resume` with the original target for an interrupted [recoverable candidate](FACTORY_HOWTOS.md#recover-an-interrupted-job). Publication needs a separate authorization.

For a [private check](PR_VERIFICATION.md#paired-or-resident-agent), discover the verification capability first. Use `factory.onboard` with target `private-check` and the approved reference. An optional headroom check runs only during readiness. Keep the original target and caller through submission and status. This route returns a verdict and cleanup state. `verification.isolations` lists configured routes, and `factory.status` with text `feedback` returns an opted-in coarse failure category. `factory.status` with `{"receipt":{"version","base","head"}}` returns `job`, `version`, `base`, `head`, `outcome` and `cleanup` after checking the operator-pinned key.

For a [disposable factory job](SOFTWARE_FACTORY.md#delegate-one-job), first call `sandbox.status`. `connected` confirms the selected engine answered its probe. Check `inline_python` and `generate_python` separately. Use [`factory.prepare`](FACTORY_OPERATIONS.md#prepare-a-project) to check pinned source in a disposable runtime, `factory.solve` for a Python goal with acceptance checks, `factory.submit` for a repository or [`sandbox.run` for supplied Python, Rust, Go or Node.js](SANDBOX_JOBS.md). Check the requested language and session options through `factory.onboard`. Standalone project tests take `test_only=true` and a pinned source. Query `factory.status` with the same target and a fresh call ID. Require a terminal result and confirmed cleanup.

The ordinary A2C handshake and discovery response include the same `isolation` object. The workspace follows the named enrollment (`named_caller`) or the local operator (`operator`). A new session with the same token keeps that workspace. `per_agent_sandbox: false` means the device provides no separate execution sandbox for each agent. Treat a missing field on older devices as unknown. For managed project execution, check [runtime readiness](OPENSHELL.md#agent-workflow) and use the sandbox lifecycle. Stop if isolated execution is required and unavailable. [Isolation between agents](LIMITS.md#isolation-between-agents)

The target scope is part of every discovery response. A Docker deployment normally exposes the container scope. Process, disk, service and network facts can therefore differ from the physical host. The agent must not describe a container observation as a host observation.

## Typed workflows

Workflow tasks share one request shape. `factory.onboard` with the task name and `{"ref":"name"}` checks readiness. `factory.progress` reads and `factory.objective` writes `{"workflow":"task","ref":"name","op":"name","input":{}}` under an operation name. Op `resume` on `factory.progress` reads back an earlier write. The response carries `workflow`, `ref`, `operation`, `roles` and `result`. The operator stores each record as owner-only `factory/native/<task>/<ref>.json` with `roles` mapping role names to caller IDs and `data`. Observed external state lives in owner-only `factory/native-remote/<task>/<ref>.json`.

| Task | Read ops | Write ops |
| --- | --- | --- |
| `check-draft` | `status` | `propose`, `request-review`, `decide`, `withdraw` |
| `pr-check` | `plan`, `status` | `check`, `report` |
| `issue-proposal` | `status` | `propose` |
| `dependency-proposal` | `status` | `propose`, `recheck` |
| `review-eligibility` | `status` | none |
| `study` | `status`, `replay-status` | `blind`, `freeze`, `replay`, `score` |
| `comparison` | `reviewer`, `agents`, `pilot` | none |
| `host-evidence` | `status` | none |
| `rollout-rehearsal` | `status` | `rehearse`, `observe` |
| `recovery-rehearsal` | `status` | `run` |
| `restore-rehearsal` | `status` | `run` |
| `device-continuity` | `capacity`, `edge` | none |
| `infra-review` | `review` | none |

## Recovery status

Send `factory.progress` with text `recovery` for an operation to read `operation`, `generation`, `effects`, `blockers` and `readback_required`. `effects` is `settled`, `pending` or `unknown`. Never replay an unknown effect. Send `factory.progress` with text `incident` for a program to read this caller's incident delivery. Only `delivered` counts as received.

## Policy rule

`status: "policy_denied"` means the caller did not receive any action for that capability. `status: "backend_unavailable"` means policy allowed an action but the current target cannot provide the backend. The agent should explain the status instead of guessing a Debian command.

## Debian limitations

- Package actions use the Debian package model and need policy approval for installation.
- Service inspection requires a service manager visible to the target.
- Machine logs require journal or syslog access.
- A container cannot inspect the host unless the deployment deliberately grants that scope.
- Windows and broad cross-platform parity are outside the current support scope.
- Local `agent.deploy` artifacts must be staged below the device deployment root. The current implementation does not verify, sandbox or update those artifacts.

## Security boundary

Remote A2C callers receive typed actions after caller filtering and policy checks. The remote interface does not expose a shell. Local operator script actions remain separate and are not part of the capability contract.

## Source of truth

The implementation is in [`src/capability.rs`](../src/capability.rs). A2C adds the contract to [`src/a2c.rs`](../src/a2c.rs). The policy and action gate remain authoritative for permission decisions.
