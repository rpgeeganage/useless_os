# Limits

This cut is an experiment. These statements are true of the current code.

## Implemented

- Local trusted directory
- Owner-signed prompt, policy, and LLM manifest
- Model hash pin
- Fail-closed boot
- Vault install, including model copy
- Driver registry with `stub`, `llama.cpp`, and `openai`
- Agent console where the terminal line is the user prompt
- Signed Agent Skills pack for every user-facing job
- Directory navigation, everyday file actions, pack and unpack, and policy-gated URL fetch
- Read-only time, health, disk, network, process, and audit-log actions
- Debian package search and install from the configured archive, with the download source shown first
- Hidden frontier key capture
- Guest agents that can be built, told to work, and killed
- Owner `llm-update` from the trusted directory
- Deterministic action gate
- Workspace path confinement
- Self-model
- `mind.ask`
- Guest build, tell, list, and kill
- CLI console
- Web console for the owning agent, with Talk and xterm.js Console views
- Debian ARM64 Docker image
- Bootable ARM64 ISO and VM disk build
- Release-tag workflow that builds those images and writes the changelog
- Local test checklist and Docker publish steps
- Audit log
- Integration tests for the main allow and deny paths

## Not implemented

- Replacement of the host operating system
- A separate mind process with kernel confinement
- Guest agents that load a second copy of the local model
- A graphical desktop for the agent civilization
- Remote or phone-based trusted source
- A/B vault slots
- Owner recovery hardware
- Multi-device management
- Encryption of the vault or workspace
- Authentication of the CLI or web caller

## Security notes for this experiment

The body trusts the local user who can run `useless` and read `owner.key`. Anyone who can read that key can sign a new bundle.

The mind is not yet isolated by a guest kernel. Confinement is the action API and path checks. In Docker, the container is the machine boundary for this cut.

Guest `guest-serve` processes are ordinary processes. `guest.kill` signals the stored pid and does not yet confirm that pid is still the spawned guest.

`bundle.sig` is verified at boot and `llm-update`. Later actions trust the vault copy and re-check the vault model hash. Vault tampering of prompt or policy after boot is outside the current checks.

Path checks reject symlinks and extra hard links at lookup time. A later replacement of that path before the open is outside the current checks.
