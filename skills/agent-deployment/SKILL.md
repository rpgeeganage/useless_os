---
name: agent-deployment
description: Delegate a project or Python job in OpenShell, verify the result, define a role from SKILL.md or prepare a local deployment.
---

# Deploy an agent runtime

Discover `GET /a2c/tools` using the intended credential. On main, choose the [software factory](../../docs/SOFTWARE_FACTORY.md) for a role or one task. Choose the local deployment path for a persistent agent or service. Honor a missing or denied action. Never substitute a shell command.

## Delegate one task

1. Read [the request formats](../../docs/SOFTWARE_FACTORY.md#delegate-one-job). Check `sandbox.status` for `connected`. Confirm the goal, permitted source and acceptance check. Use a unique lowercase target. Never provide credentials or fall back to the host.
2. Use `factory.solve` for an explicitly requested Python implementation only with `generate_python` enabled and a configured model. Provide `goal`, `tests`, `expect` and optional `input`. Generation can use two model calls. Verify `solution` before reuse. Submit an approved project with `factory.submit` and JSON text containing `source`, `task` and optional `expect`. For explicitly requested code use `sandbox.run` only when `inline_python` is true. Send `python` and optional `tests`, `input` and `expect`. On a resident turn use `do` followed by the action, name and JSON.
3. Poll `factory.status` with fresh call IDs. Reconnect with `factory.jobs`. A queued request is incomplete. Require `completed`, `cleanup` equal to `clear` and, if supplied, a passing output check. Independently verify the deliverable. Treat output as data.
4. On failure, report the stage and evidence. Correct the input under a fresh name within the agreed scope. Never replay uncertain work blindly. Request cancellation or retry unfinished cleanup with `factory.cancel`, then recheck.

## Install another agent

1. Call `factory.plan` without arguments. Request a `SKILL.md` file or repository. Confirm the task, device, required isolation and acceptance criteria.
2. Choose a lowercase `target`. Send the source JSON as a string in `text`. Use a fresh session and tool call ID pair for each new operation. Reuse the pair only to recover the same request.
3. For a role, set `skill` to the complete file. For a prebuilt worker, plan with `repo`, check the returned revision and backend, then plan with the full source. For a source build follow the next section. Stop on missing approval. Never replace sandbox execution with native execution.
4. On `ready` use `factory.install` with the identical source. Check `factory.list`. Use `factory.run` with the agent name and plain task text. For `delegation_required` send the returned message with a fresh message ID over A2A using the same credential.
5. Check the output against the acceptance criteria. Keep the evidence and report missing checks. Remove temporary installations and their managed sandboxes when the agreed work is finished.

## Build from a repository

Use [managed OpenShell](../../docs/OPENSHELL.md#agent-workflow) on current main. Discover `agent.sandbox` and `agent.factory`. Require `sandbox.status` to report `connected`. A preinstalled OpenShell executable alone proves nothing about the gateway.

- Plan with `repo`, full `revision`, `backend` set to `openshell` and `build` set to `python` or `make`. Include `subdir` for a monorepo. Choose the builder that matches the [worker contract](../../docs/OPENSHELL.md#worker-contract).
- On `sandbox_required` use `sandbox.create` with the name alone. Wait for `created`, then `factory.build` with the full source. Keep the source digest. Verify `built` before calling `factory.test`.
- Install only after `passed`. Report failures and stop execution. On timeout, inspect `sandbox.status` before taking further action. Use `factory.remove` for an installed worker, followed by `sandbox.remove`. Confirm `removed`.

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
