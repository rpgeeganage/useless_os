# OpenClaw on Debian Useless OS

**Status:** experimental integration on current `main`. It is not included in the published `v0.1.2` release.

This is the OpenClaw integration path. OpenClaw remains the agent runtime.
Useless OS remains the Debian computer and policy boundary. The generic agent
deployment API can supervise a staged runtime, but it does not install or
configure OpenClaw for you.

```text
OpenClaw Gateway -> MCP stdio bridge -> Useless OS A2C -> Debian capabilities
```

The bridge is [`integrations/openclaw/mcp_server.py`](../integrations/openclaw/mcp_server.py).
It fetches the authorized catalog from `GET /a2c/tools`, maps each advertised
action to an MCP tool, and forwards calls through the authenticated A2C
handshake and action protocol. It does not execute a shell and does not expose
actions that the Useless OS caller cannot use.

## Delegate a factory job

If the paired catalog includes them, use `useless_os__sandbox_status`, `useless_os__factory_prepare` and `useless_os__factory_submit` for an approved project. `useless_os__sandbox_run` requires explicit inline Python opt-in. `useless_os__factory_solve` also needs model generation enabled. Read `useless_os__factory_status` with the same target. Follow the [job contract](SOFTWARE_FACTORY.md#delegate-one-job). The bridge forwards these calls. The device selects Docker, OpenShell, gVisor or a configured Kata runtime. Use the reported backend for managed source builds.

For a [project repair](FACTORY_WORKFLOWS.md), check for `useless_os__factory_discover`, `useless_os__factory_execute` and `useless_os__factory_artifacts`. A workflow can verify proposed files or delegate a goal to an approved builder. Use the same caller to collect the signed evidence. Keep publication rights out of a general-purpose bridge enrollment.

## What this proves

The test checks whether a real OpenClaw Gateway can use Useless OS as its Debian
computer through typed capabilities. A successful chat response is insufficient
evidence. Read the resulting file back from Useless OS and inspect the tool
trace. Local bridge tests and the earlier stub trial do not establish a live Gateway result.

Suggested first request:

> Read `run-27.log` through Useless OS, explain the stopping cause, and write
> `openclaw-report.txt` in the workspace. Do not use shell access.

The expected proof has a `file.read` call, a `file.write` call, a successful
readback of `openclaw-report.txt`, and no shell or arbitrary command call.

## Setup

1. Start a Debian Useless OS device and its web listener. Use the [Docker
   guide](DOCKER.md) or a bootable Debian image.
2. Enroll a named caller with only the actions required for the demo. Keep the
   token in a file readable only by the OpenClaw account.
3. Check the bridge against the live device.

```sh
chmod 600 /path/to/useless-os-agent.token
USELESS_OS_URL=http://127.0.0.1:8787 \
USELESS_OS_TOKEN_FILE=/path/to/useless-os-agent.token \
python3 integrations/openclaw/mcp_server.py --check
```

4. Merge [`integrations/openclaw/openclaw.mcp.example.json`](../integrations/openclaw/openclaw.mcp.example.json)
   into the OpenClaw configuration. Change the bridge path to an absolute path
   on the machine that runs the Gateway.
5. Reload the OpenClaw Gateway and confirm the discovered tools have names such
   as `useless_os__file_read` and `useless_os__health_read`.

The detailed integration notes are in
[`integrations/openclaw/README.md`](../integrations/openclaw/README.md).

## Security boundary

- Useless OS filters the A2C catalog before OpenClaw sees it.
- The bridge uses a named caller token and inherits its policy.
- Denied and unavailable actions remain explicit errors.
- The token is never placed in prompts or tool results.
- Keep OpenClaw on loopback or a private network during evaluation.
- Review OpenClaw channels, plugins and sandbox settings before connecting
  external users.

## Scope and limitation

This bridge integration runs OpenClaw as a separate non-root Linux service or
container on the same machine or private Docker network. The optional generic
deployment API can launch a runtime from a staged executable, but it does not
bundle OpenClaw into the Useless OS image, download it, configure it, or certify
arbitrary OpenClaw skills as safe. Debian is the supported Useless OS target
for this demo.
