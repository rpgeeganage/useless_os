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
| Mind | The owning agent. The console line is its user prompt. |
| Vault | Byte-for-byte copy of the last verified prompt, policy, skills, manifest, and model. |
| Self-model | JSON record of identity, hashes, driver, rights, guests, and health. |
| Guests | Named natural-language agents owned by the body. |
| Machine | Debian 13 ARM64 container for this cut. |

## Boot order

1. Load the pinned owner public key.
2. Fetch prompt, policy, Agent Skills, LLM manifest, and model from the trusted source.
3. Verify hashes, driver allow list, and signature.
4. Install the vault.
5. Mark the device booted.
6. Accept mind actions.

If verification fails, boot stops and does not install the bad bundle.

## Action path

```text
mind request
   -> init/config check
   -> boot check
   -> policy allow list
   -> typed handler
   -> driver, if the action is mind.ask
   -> audit line
   -> result
```

The mind never opens the owner key, never writes the vault, never selects a driver, and never talks to the network through this runtime.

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

This cut runs as Debian userspace in Docker. It does not replace the kernel. See [Limits](LIMITS.md).

## Full behavior

[How Useless OS works](HOW_IT_WORKS.md) is the complete description of this cut.
