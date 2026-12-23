# Architecture

Useless OS is an experimental agent-first CLI appliance.

The device exists to run one owning agent. The body is the runtime. The mind is the caller that requests actions. Prompt, policy, skills, driver, and model enter only from a trusted location. The owning mind can build guest agents. The body owns those guests.

## Parts

| Part | Role in this cut |
|---|---|
| Owner | Recovery root. Represented by the Ed25519 key in `owner.key`. |
| Trusted source | Pinned directory with prompt, policy, skills, `llm.json`, model, and `bundle.sig`. |
| Body | `useless`. Verifies the bundle, installs the vault, enforces policy, loads the LLM driver, builds and kills guests. |
| Driver | Compiled adapter. `stub` for host tests. `llama.cpp` for the Docker image. |
| Mind | The resident owning agent. Console, web, and `intend` attach to that owner. |
| Vault | Byte-for-byte copy of the last verified prompt, policy, skills, manifest, and model. |
| Self-model | JSON record of identity, hashes, driver, rights, guests, health, disk, devices, world facts, and reminders. |
| World | Durable facts, reminders, gaps, backup, and a named watch guest. |
| Patrol | Owner watch of disk, memory, model, guests, and due reminders. |
| Guests | Named natural-language agents owned by the body. |
| Flipper | Companion device. The body talks to it. It does not run the owning mind. |
| Events | USB, disk, network, and Flipper changes. The owner pushes a notice to the open console. |
| Machine | Debian 13 container, ARM64 or x86_64 ISO, or Raspberry Pi image. |

## Boot order

1. Load the pinned owner public key.
2. Fetch prompt, policy, Agent Skills, LLM manifest, and model from the trusted source.
3. Verify hashes, driver allow list, and signature.
4. Install the vault.
5. Mark the device booted.
6. Start the resident owner.
7. Accept mind actions through that owner.

If verification fails, boot stops and does not install the bad bundle.

## Action path

```text
mind request
   -> init/config check
   -> boot check
   -> policy allow list
   -> typed handler
   -> driver, if the action is mind.ask or mind.enhance
   -> OS tool, if the action is net.fetch, file.download, browse.open, cam.snap, screen.snap, pkg.search, or pkg.install
   -> audit line
   -> result
```

The mind never opens the owner key, never writes the vault, and never selects a driver. Network and package work go through typed body actions. The body uses the normal OS tools underneath.

## LLM update path

```text
owner replaces trusted model or llm.json
   -> sign
   -> llm-update
   -> verify signature and model hash
   -> refuse if prompt, policy, or skills changed
   -> copy verified model into the vault
```

## Privilege split

The body is trusted for this experiment. The mind is not. The driver is a body component. The action API is the only intended path for mind effects.

## Current limits

This cut runs as Debian userspace in Docker. The machine underneath stays a normal Debian OS. User requirements are handled in user land through skills and typed body actions. It does not replace the kernel. See [Limits](LIMITS.md).

## Full behavior

[How Useless OS works](HOW_IT_WORKS.md) is the complete description of this cut.
