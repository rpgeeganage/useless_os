# OpenClaw on Useless OS

This integration lets an OpenClaw Gateway use a Debian Useless OS appliance as
its computer. OpenClaw remains the agent runtime. Useless OS remains the
device boundary and decides which typed actions the caller can use.

```text
OpenClaw Gateway -> MCP stdio bridge -> Useless OS A2C -> Debian capabilities
```

The bridge discovers the caller's actual A2C catalog from `GET /a2c/tools`.
Each approved action becomes an MCP tool. A denied or unavailable action stays
an explicit MCP error. The bridge never invokes a shell and never invents a
tool that Useless OS did not advertise.

## Requirements

- A running Debian or Debian-based Useless OS device with its web listener
- A named Useless OS caller token with the actions needed by the demo
- OpenClaw Gateway on Linux
- Python 3.10 or newer for the bridge

OpenClaw's MCP configuration is normally stored in its configuration file. The
repository contains a mergeable example in
[`openclaw.mcp.example.json`](openclaw.mcp.example.json).

## Run the bridge

Keep the token in a file readable only by the account running OpenClaw. Do not
put a token in a command argument or commit it to the repository.

```sh
chmod 600 /path/to/useless-os-agent.token
USELESS_OS_URL=http://127.0.0.1:8787 \
USELESS_OS_TOKEN_FILE=/path/to/useless-os-agent.token \
python3 integrations/openclaw/mcp_server.py --check
```

The check prints the action names that the caller can use. To register the
bridge with OpenClaw, merge the example's `mcp.servers.useless-os` entry into
the OpenClaw configuration. Change the `args` path to the absolute path of
this checkout. Restart or reload the OpenClaw Gateway after changing MCP
configuration.

The tools appear with names such as:

```text
useless_os__file_read
useless_os__file_write
useless_os__health_read
```

Their descriptions include the canonical Useless OS action and capability.
OpenClaw should call only tools returned by MCP discovery.

## First proof

Ask OpenClaw:

> Read `run-27.log` through Useless OS, explain the stopping cause, and write
> `openclaw-report.txt` in the workspace. Do not use shell access.

Then verify the result through the Useless OS API or console. The proof is
valid only when the file is read back from the device and the tool trace shows
the typed file actions. A completed OpenClaw message alone does not prove that
the file exists.

## Security boundary

- The bridge uses a named A2C token and inherits its policy.
- Useless OS filters the catalog before OpenClaw sees it.
- The bridge exposes no `exec`, `shell`, or arbitrary command tool.
- The Useless OS token remains outside OpenClaw prompts and tool results.
- Keep the Gateway bound to loopback or a private network for this demo.
- Review OpenClaw's own channel, plugin, and sandbox policy before connecting
  external users.

## Current scope

This is a real tool bridge for a running OpenClaw Gateway. It does not bundle
OpenClaw into the Useless OS image, and it does not claim that arbitrary
OpenClaw skills are safe. The first supported runtime is a Debian Useless OS
device with OpenClaw running as a separate non-root service on the same Linux
machine or private Docker network.
