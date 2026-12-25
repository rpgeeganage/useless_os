# Agent runtime deployment

Useless OS exposes a typed deployment surface for an agent runtime or service that lives on the same Debian computer. The runtime can be a gateway, worker, evaluator, local API or another long-running agent program. OpenClaw is one possible consumer, but it is not bundled, installed, or required by Useless OS.

This is an experimental first implementation. It gives an agent a stable lifecycle API while keeping the executable boundary explicit.

## What is implemented

The `agent.deployments` capability provides these actions.

| Action | Target | Text | Result |
| --- | --- | --- | --- |
| `agent.deploy` | deployment name | JSON manifest | Validate, record and optionally start an agent or service runtime |
| `agent.list` | none | none | List deployment records |
| `agent.status` | deployment name | none | Read the current process state |
| `agent.stop` | deployment name | none | Send `SIGTERM` to the recorded process |
| `agent.restart` | deployment name | none | Start the saved manifest again |
| `agent.remove` | deployment name | none | Stop and remove the deployment record |
| `agent.logs` | deployment name | `stdout` or `stderr` | Read the last 32 KiB of captured output |

The actions are available through the normal policy and A2C discovery response. A model request that changes a deployment still follows the existing approval and policy path.

## Stage an artifact

The runtime executable must already be present at:

```text
<Useless OS home>/deployments/artifacts/<deployment-name>/
```

The manifest names an executable relative to that directory. Useless OS launches it with `std::process::Command`, never through a shell. The command must be an executable file inside the deployment's artifact directory. This prevents a manifest from escaping into an arbitrary host path.

The manifest has these important fields.

| Field | Required | Meaning |
| --- | --- | --- |
| `name` | yes | Lowercase deployment identifier. It must match the action target. |
| `kind` | no | `agent` for an agent runtime or `service` for a local SaaS component. Defaults to `agent`. |
| `runtime` | yes | Short label for the runtime implementation. It is metadata, not a package resolver. |
| `architecture` | no | Optional host architecture, such as `arm64`/`aarch64` or `amd64`/`x86_64`. If supplied, it must match the current Useless OS host. |
| `command` | yes | Executable path relative to the staged artifact directory. |
| `args` | no | Arguments passed directly to the executable. |
| `env` | no | Environment values. Do not put credentials here. |
| `workspace` | no | Workspace relative to the deployment workspace root. |
| `start` | no | Start immediately when `true`. Defaults to `true`. |

Example artifact on a development home:

```sh
mkdir -p "$DEMO/home/deployments/artifacts/researcher"
cat > "$DEMO/home/deployments/artifacts/researcher/agent" <<'SH'
#!/bin/sh
echo "runtime started"
sleep 3600
SH
chmod 755 "$DEMO/home/deployments/artifacts/researcher/agent"
```

The current release does not download, verify, unpack or upgrade artifacts. Stage them using an operator-controlled process until the artifact acquisition capability is implemented.

## Deploy with the CLI

Boot a development device first, then submit a manifest.

```sh
target/debug/useless --home "$DEMO/home" do agent.deploy researcher --text \
  '{"name":"researcher","kind":"agent","runtime":"example-worker","version":"0.1.0","architecture":"arm64","command":"agent","args":[],"env":{},"start":true}'

target/debug/useless --home "$DEMO/home" do agent.status researcher
target/debug/useless --home "$DEMO/home" do agent.logs researcher --text stdout
target/debug/useless --home "$DEMO/home" do agent.stop researcher
```

The same actions are available to a connected agent after it discovers `/a2c/tools`. The agent should read the capability limitation and report `policy_denied` or `backend_unavailable` rather than guessing a platform command.

## Agent-to-agent handoff

An external agent can hand a deployment request to the [agent deployment skill](../skills/agent-deployment/SKILL.md). The receiving Useless OS agent treats the request as data, checks `kind`, `name`, `runtime`, `command` and `architecture`, and then submits the typed manifest. It can report status and logs back to the handing-off agent without asking that agent to learn `systemd`, Docker or Raspberry Pi commands.

The first implementation is local. `kind: "service"` means a long-running SaaS component is being run on this Useless OS computer. It does not create a remote cloud account, deploy to a provider, pull an image or configure DNS. A managed SaaS deployment needs a future provider-specific adapter with its own credentials and policy.

## Target matrix

The same contract is intended to hide host details across small devices and Debian compute.

| Target | Current status | Requirement |
| --- | --- | --- |
| Raspberry Pi running Debian or a Debian-derived Useless OS image | Supported for local staged runtimes | Build the executable for the Pi architecture, usually `arm64`/`aarch64`, and keep artifact storage persistent. |
| Other small Debian SBC or mini PC | Supported for local staged runtimes | Use an executable built for the device architecture and enough storage for its workspace and logs. |
| Debian cloud VM | Supported for local staged runtimes | Run Useless OS inside the VM and stage the executable on that VM. The process sees the VM's kernel and permissions. |
| Debian container | Supported within the container scope | Mount or copy the artifact into the deployment root. The process cannot control the physical host outside the container's permissions. |
| Managed cloud or hosted SaaS provider | Not implemented | Add a provider adapter, credential policy, remote state and rollback semantics before advertising remote deployment. |

`architecture` is an optional safety check. When present, Useless OS rejects a manifest that does not match the current host. It does not cross-compile or translate an artifact.

## What this does not claim

- It does not make the runtime a guest agent. Guest agents are still the Useless OS `guest.build` feature.
- It does not bundle OpenClaw or certify OpenClaw skills.
- It does not provide a malware sandbox. A deployed process shares the target's kernel and the permissions of the Useless OS service.
- It does not install packages, pull containers, or fetch code from the network.
- It does not yet enforce CPU, memory, filesystem, network, restart or signed-artifact limits.

Those are separate product capabilities. The next safe layer is verified artifact acquisition, followed by resource and network policy. Until then, use a disposable Debian VM or container when the runtime is untrusted.

## Product boundary

The useful abstraction is a **computer deployment control plane**. An agent asks Useless OS to deploy, inspect, stop or collect logs from a runtime. The agent does not need to learn `systemd`, Docker, `supervisord` or host-specific process commands. Useless OS owns the translation and policy decision for its supported Debian target.
