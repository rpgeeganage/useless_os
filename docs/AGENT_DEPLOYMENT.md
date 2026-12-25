# Agent runtime deployment

Useless OS exposes a typed deployment surface for an agent runtime that lives on the same Debian computer. The runtime can be a gateway, worker, evaluator or another long-running agent program. OpenClaw is one possible consumer, but it is not bundled, installed, or required by Useless OS.

This is an experimental first implementation. It gives an agent a stable lifecycle API while keeping the executable boundary explicit.

## What is implemented

The `agent.deployments` capability provides these actions.

| Action | Target | Text | Result |
| --- | --- | --- | --- |
| `agent.deploy` | deployment name | JSON manifest | Validate, record and optionally start a runtime |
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
  '{"name":"researcher","runtime":"example-worker","version":"0.1.0","command":"agent","args":[],"env":{},"capabilities":[],"start":true}'

target/debug/useless --home "$DEMO/home" do agent.status researcher
target/debug/useless --home "$DEMO/home" do agent.logs researcher --text stdout
target/debug/useless --home "$DEMO/home" do agent.stop researcher
```

The same actions are available to a connected agent after it discovers `/a2c/tools`. The agent should read the capability limitation and report `policy_denied` or `backend_unavailable` rather than guessing a platform command.

## What this does not claim

- It does not make the runtime a guest agent. Guest agents are still the Useless OS `guest.build` feature.
- It does not bundle OpenClaw or certify OpenClaw skills.
- It does not provide a malware sandbox. A deployed process shares the target's kernel and the permissions of the Useless OS service.
- It does not install packages, pull containers, or fetch code from the network.
- It does not yet enforce CPU, memory, filesystem, network, restart or signed-artifact limits.

Those are separate product capabilities. The next safe layer is verified artifact acquisition, followed by resource and network policy. Until then, use a disposable Debian VM or container when the runtime is untrusted.

## Product boundary

The useful abstraction is a **computer deployment control plane**. An agent asks Useless OS to deploy, inspect, stop or collect logs from a runtime. The agent does not need to learn `systemd`, Docker, `supervisord` or host-specific process commands. Useless OS owns the translation and policy decision for its supported Debian target.
