# Debian agent API

[Useless OS](../README.md) gives an agent a computer through typed capabilities. The agent chooses a capability such as `storage.files` or `system.health`. It does not choose Debian commands.

## Current promise

The first supported target is the Debian appliance and Debian-based Linux containers. The same A2C discovery response also reports the target scope, platform, distribution, architecture and support level.

An agent must call `GET /a2c/tools` before using the device. The response contains:

- `capability_contract`, which is currently `1.0`
- `target.scope`, such as `container` or `host`
- `target.platform`, `target.distribution` and `target.architecture`
- `capabilities`, which contain status, effect, backend and limitations
- `tools`, which contain the policy-approved action names and their canonical capability

Example shape:

```json
{
  "capability_contract": "1.0",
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
| `agent.deployments` | Launch and supervise staged agent or local service runtimes | `agent.deploy`, `agent.list`, `agent.status`, `agent.stop`, `agent.restart`, `agent.remove`, `agent.logs` |
| `jobs` | Submit and inspect durable work | `job.*` |

The action names remain available for compatibility. The canonical capability names are the contract that new agents should use in their reasoning and skill instructions.

This table maps the action vocabulary. Check the returned `actions` array before making a request. For example, the [deployment lifecycle](AGENT_DEPLOYMENT.md) is available to a permitted local operator. The current A2C caller filter excludes `agent.*`, package actions and machine log reads. A capability can appear with an empty list.

## Scope rule

The target scope is part of every discovery response. A Docker deployment normally exposes the container scope. Process, disk, service and network facts can therefore differ from the physical host. The agent must not describe a container observation as a host observation.

## Policy rule

`status: "policy_denied"` means the caller did not receive any action for that capability. `status: "backend_unavailable"` means policy allowed an action but the current target cannot provide the backend. The agent should explain the status instead of guessing a Debian command.

## Debian limitations

- Package actions use the Debian package model and need policy approval for installation.
- Service inspection requires a service manager visible to the target.
- Machine logs require journal or syslog access.
- A container cannot inspect the host unless the deployment deliberately grants that scope.
- Windows and broad cross-platform parity are outside the current support scope.
- Deployment artifacts must be staged below the device deployment root. The current implementation does not verify, sandbox or update those artifacts.

## Security boundary

Remote A2C callers receive typed actions after caller filtering and policy checks. The remote interface does not expose a shell. Local operator script actions remain separate and are not part of the capability contract.

## Source of truth

The implementation is in [`src/capability.rs`](../src/capability.rs). A2C adds the contract to [`src/a2c.rs`](../src/a2c.rs). The policy and action gate remain authoritative for permission decisions.
