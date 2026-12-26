# Handover plan for the agent-native Debian capability layer

This document is written for a coding agent with limited reasoning ability. Follow the steps in order. Do not invent new protocol names, add shell access, or broaden the supported operating systems.

## Objective

Make Useless OS expose a stable computer interface to agents. Agents should use typed capabilities and should not need to know whether the implementation uses Debian commands, Linux files, a container, or a VM.

The first implementation target is the Debian appliance and Debian-based Linux containers.

## Already implemented in the current capability work

1. `src/capability.rs` defines contract version `1.0`.
2. A2C `/a2c/tools` now reports target scope, platform, distribution, architecture and support level.
3. A2C tool entries include a canonical capability name.
4. Capability status distinguishes `available`, `policy_denied` and `backend_unavailable`.
5. The response documents limitations for containers, services, logs and Debian packages.
6. Unit tests cover stable mappings and shell exclusion.

## Required architecture

Keep this flow:

```text
Agent
  -> A2C capability discovery
  -> caller and policy filtering
  -> typed action gate
  -> Debian backend
  -> target scope
```

Platform commands are implementation details. They must not appear in agent prompts, capability names or remote request schemas.

## Next implementation tasks

### Task 1. Add typed request and response schemas

Create schemas for the core capabilities. Each schema must include:

- capability name
- request fields
- response fields
- effect, either `read`, `write` or `read_write`
- stable error codes
- required permission

Start with `storage.files`, `system.health`, `runtime.processes`, `runtime.logs`, `network.status` and `jobs`.

Do not remove the existing action names. They remain the dispatch names for compatibility.

### Task 2. Normalize errors

Use these error codes for new capability responses:

```text
invalid_request
permission_denied
capability_unavailable
target_not_found
resource_limit
unknown_outcome
```

Do not expose raw `systemctl`, `apt`, `journalctl` or operating-system error text as the only explanation. A human-readable detail may accompany the stable code.

### Task 3. Introduce backend interfaces

Add small Rust traits around the existing implementations:

```text
StorageBackend
ProcessBackend
ServiceBackend
LogBackend
NetworkBackend
PackageBackend
```

Move direct Debian and Linux calls behind these traits. Keep the first concrete implementations Debian-focused. Do not implement fake support for another operating system.

### Task 4. Make scope explicit in action results

Add target metadata to observation results where practical:

```json
{
  "target_scope": "container",
  "platform": "linux",
  "distribution": "debian",
  "architecture": "amd64",
  "value": {}
}
```

Never claim that container state is host state.

### Task 5. Add Debian conformance tests

Tests must verify:

1. `/a2c/tools` returns contract version `1.0`.
2. File and health capabilities are visible when policy allows them.
3. A denied action is reported as `policy_denied`.
4. Service capability reports backend availability correctly.
5. Container scope is reported when `/.dockerenv` or `container` is present.
6. A remote caller cannot receive `shell`, `script.run` or `code.run` through this contract.
7. A capability result includes scope metadata before a value is interpreted.

Run:

```sh
cargo fmt --check
cargo test --locked
```

## Do not do these things

- Do not add a remote shell action.
- Do not make an agent parse `apt`, `systemctl`, `journalctl`, `nmcli` or `/proc` output.
- Do not report a capability as available when its backend is missing.
- Do not silently treat a Docker container as the host.
- Do not add Windows support while completing this plan.
- Do not change policy defaults just to make a test pass.
- Do not remove the existing A2C action names.

## Acceptance criteria

The work is complete when all of these are true:

- A new agent can discover the contract with one A2C request.
- The agent can select a canonical capability without knowing Debian commands.
- The response explains policy denial and backend unavailability separately.
- The Debian target passes the conformance tests.
- Remote callers remain unable to run arbitrary shell or local scripts.
- The documentation matches the actual response fields.

## Product boundary

The computer abstraction now includes an experimental [software factory](SOFTWARE_FACTORY.md) for caller-defined roles, reviewed workers and [sandboxed builds](OPENSHELL.md). Swarms, tenant isolation and Windows support remain outside this plan.
