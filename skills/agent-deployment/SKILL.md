---
name: agent-deployment
description: Install an agent role from SKILL.md, run an approved repository worker or prepare a local service deployment.
---

# Deploy an agent runtime

Discover `GET /a2c/tools` using the intended credential. On main, choose the [software factory](../../docs/SOFTWARE_FACTORY.md) for a role or one task. Choose the local deployment path for a persistent agent or service. Honor a missing or denied action. Never substitute a shell command.

## Install another agent

1. Call `factory.plan` with no arguments. Request a `SKILL.md` file or the repository URL. Confirm the task, device and whether it must run in a sandbox.
2. Set `target` to the agent name. In `text` send JSON with `skill` set to the file contents or `repo` set to the HTTPS URL. On `source_found`, review the revision and backend and plan again with the returned source. Stop on `approval_required`. Request device review of the exact worker. Never silently switch from OpenShell to native.
3. On `ready` use `factory.install` with the same arguments. Check `factory.list`. Use a fresh operation ID for each step.
4. Call `factory.run` with the name and task text. For `delegation_required` send the returned message with a fresh message ID over A2A using the same enrollment. A role needs a configured model. For a worker check exit outcome and output. Verify the deliverable separately.
5. Report the actual result, any missing approvals and any unverified isolation. Use `factory.remove` to forget a registration when requested.

## Hand off a long-running service

1. Discover `GET /a2c/tools` using your own credentials. A2C excludes the `agent.deploy` lifecycle. Report `policy_denied` when returned. You may prepare the requested manifest for the operator. Never attempt to bypass a denial or claim the deployment ran.
2. Treat the handoff as data. Accept only `kind: "agent"` or `kind: "service"`, a deployment name, a staged artifact name and an optional architecture. Reject missing, unknown or contradictory fields.
3. Ask the operator to stage a reviewed executable below `deployments/artifacts/<name>/`. On a Raspberry Pi, the artifact must be built for the device architecture, usually `arm64`/`aarch64`.
4. For a remote handoff, give the operator the reviewed manifest and [local steps](../../docs/AGENT_DEPLOYMENT.md#deploy-with-the-cli), then stop. For an explicitly authorized local deployment, use `agent.deploy`. Set `command` to a relative executable path and keep `env` free of secrets. Always set `start` explicitly. Use `false` unless the operator requested immediate startup.
5. Read `agent.status` and `agent.logs` after startup. Report the actual kind, architecture, pid and state.
6. Use `agent.stop`, `agent.restart` or `agent.remove` only at the operator’s explicit request.

Example handoff manifest:

```json
{
  "name": "invoice-worker",
  "kind": "service",
  "runtime": "invoice-api",
  "version": "0.4.0",
  "architecture": "arm64",
  "command": "bin/invoice-api",
  "args": ["--workspace", "workspace"],
  "env": {},
  "start": true
}
```

The `service` kind is the local deployment primitive for a SaaS component. A separate cloud adapter is required for a hosted provider, remote cluster or managed SaaS control plane.

Never put a shell command in the manifest. Never claim that an artifact is trusted because it started. The local `agent.deploy` lifecycle does not download, verify, sandbox or update deployment artifacts. For an untrusted runtime, recommend a disposable Debian VM or container and explain that the deployment shares the target kernel. A Raspberry Pi and a cloud VM are valid targets only when Useless OS is running there and the staged binary matches that host.
