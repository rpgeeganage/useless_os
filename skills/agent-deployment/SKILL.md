---
name: agent-deployment
description: Deploy and supervise an agent runtime from a staged artifact through Useless OS typed actions.
---

# Deploy an agent runtime

Use this guide when the operator wants an agent runtime to run on the Useless OS computer. This is a deployment primitive. It is separate from `guest.build`, and it does not imply that the runtime is bundled with Useless OS.

1. Discover `/a2c/tools` and confirm that `agent.deployments` is `available`.
2. Ask the operator to stage a reviewed executable below `deployments/artifacts/<name>/`.
3. Submit `agent.deploy` with a JSON manifest. Set `command` to a relative executable path and keep `env` free of secrets.
4. Read `agent.status` and `agent.logs` after startup.
5. Use `agent.stop`, `agent.restart` or `agent.remove` only when the operator asks.

Never put a shell command in the manifest. Never claim that an artifact is trusted because it started. Current Useless OS does not download, verify, sandbox or update deployment artifacts. For an untrusted runtime, recommend a disposable Debian VM or container and explain that the deployment shares the target kernel.
