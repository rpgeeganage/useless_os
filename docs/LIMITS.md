# Limits

This cut is an experiment. These statements are true of the current code.

## Implemented

- Local trusted directory
- Owner-signed prompt, policy, and LLM manifest
- Model hash pin
- Fail-closed boot
- Vault install, including model copy
- Driver registry with `stub` and `llama.cpp`
- Owner `llm-update` from the trusted directory
- Deterministic action gate
- Workspace path confinement
- Self-model
- `mind.ask`
- Guest spawn, list, and kill
- CLI console
- Debian ARM64 Docker image
- Audit log
- Integration tests for the main allow and deny paths

## Not implemented

- A bootable kernel or ISO
- Replacement of the host operating system
- A separate mind process with kernel confinement
- An automatic model loop that calls `mind.ask` without an operator
- Real guest agents with their own policy subset
- Use of `Policy::guest_subset()`
- Network allow rules
- Remote or phone-based trusted source
- A/B vault slots
- Owner recovery hardware
- Multi-device management
- Encryption of the vault or workspace
- Authentication of the CLI caller
- A graphical interface

## Security notes for this experiment

The body trusts the local user who can run `useless` and read `owner.key`. Anyone who can read that key can sign a new bundle.

The mind is not yet isolated by a guest kernel. Confinement is the action API and path checks. In Docker, the container is the machine boundary for this cut.

Guest `sleep` processes are ordinary processes. Killing them tests body ownership of guest lifetime. `guest.kill` signals the stored pid and does not yet confirm that pid is still the spawned `sleep`.

`bundle.sig` is verified at boot and `llm-update`. Later actions trust the vault copy and re-check the vault model hash. Vault tampering of prompt or policy after boot is outside the current checks.

Path checks reject symlinks and extra hard links at lookup time. A later replacement of that path before the open is outside the current checks.
