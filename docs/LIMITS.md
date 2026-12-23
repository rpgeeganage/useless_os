# Limits

This working tree is an experiment. These statements are true of the current code. The published tag `v0.0.3` is a different cut. Unreleased bench features are not shipped.

## Restricted bench profile

The intended bench profile is for investigating a failed test. Until that profile is signed and verified, treat these operations as disabled or unverified:

- archive (`file.pack`, `file.unpack`, `world.backup`)
- copy (`file.copy`, `dir.copy`, `media.copy_in`, `media.copy_out`)
- move (`file.move`)
- download (`file.download`)
- browser (`browse.open`)
- removable disk (`media.list`, `media.copy_in`, `media.copy_out`)

The development profile still lists many of those actions. That does not make them verified on a bench image.

## Implemented

- Local trusted directory
- Owner-signed prompt, policy, and LLM manifest
- Model hash pin
- Fail-closed boot
- Vault install, including model copy
- Driver registry with `stub`, `llama.cpp`, and `openai`
- Agent console where the terminal line is the user prompt
- Signed Agent Skills pack for every user-facing job
- Console and web ASCII banner, bigger-LLM notice, and live USB or device-connect notices
- Desktop jobs through the console and web viewer: browse a page, use the camera, show pictures, take a screenshot, list sound devices, play a workspace sound, use the clipboard, copy files to and from a removable disk the body lists, and browse workspace files. `browse.open` renders the page on this device and streams that view to the web console. It does not open the operator desktop browser
- World facts, reminders, missing-job gaps, workspace backup, a named watch guest, and a sentinel patrol of disk, memory, model, guests, and due reminders
- Web console world map of patrol, facts, reminders, and the watch guest
- Directory navigation, everyday file actions, folder copy, file download, pack and unpack, and policy-gated URL fetch
- Rig mind loop for `llama.cpp` and `openai`, with body actions as native tools. Host tests still use the stub JSON loop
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
- Resident owning agent with durable history
- Web console for the owning agent, with Talk as the home surface and tabs for Desktop, Files, Features, Agents, and Device
- Linux process, service, connection, user, and machine-log actions
- Flipper Zero companion actions over USB, with Bluetooth discovery. Guests cannot use those actions
- Guest history and revive after owner start
- Previous vault copy on boot
- Debian ARM64 Docker image
- Bootable ARM64 ISO and VM disk build
- x86_64 ISO and VM disk build
- Raspberry Pi ARM64 disk image build
- Release-tag workflow that builds those images on split runners and writes the changelog
- Local test checklist and Docker publish steps
- Audit log
- Integration tests for the main allow and deny paths
- Boot capacity ranks and a user notice when later ranks stay off
- SQLite agent memory for the owner and each guest
- Unconfined user-land `script.run`
- Local mail, internet mail through SMTP, calendar, speech, Wi-Fi list and join, vault lock and unlock, caller authentication on the CLI and the web page, and peer list, login, status, and tell
- Chat Wi-Fi and SMTP setup through `secret.ask`. The console and the web Talk form capture the secret. The mind never receives it
- A2C Wi-Fi and SMTP config for another agent: `wifi.list`, `wifi.join`, `wifi.status`, `mail.setup`, `mail.status`, `secret.store`, and `secret.status`
- User-land Python 3 and JavaScript write and run, jailed away from system writes
- A2A tasks for the owning mind, ACP sessions for an editor or client, and A2C typed body actions for a remote brain. Remote callers do not get a shell or `script.run`. A2A and ACP use the guest subset minus `script.run`. A2C can still configure Wi-Fi and SMTP
- Caller-scoped A2A tasks and ACP sessions. `peer.login` stores a named caller token
- No factory caller passphrase. Localhost leaves authentication off until `secret.ask auth` and `auth.enable`. A public web listener requires authentication immediately
- Per-caller tokens, per-caller A2A and ACP history, LAN peer discovery, and `peer.tell` over A2A
- A cold-start documentation path in `docs/LEARN.md` and a 92-skill catalog in `docs/SKILLS.md`
- A read-only check workflow file and a release-manifest checker. Hosted CI is UNRUN
- A dry-run soak monitor. A real seven-day device soak is UNRUN
- A web Features panel that lists every capacity feature as on or off, and a web Agents panel that shows the A2A, ACP, and A2C channel and can issue or revoke a caller token after authentication is on

## Not implemented

- A signed bench image built from `profiles/bench`
- A passing bench evaluation unit suite. Two fake-backend tests currently error
- Hosted CI results for this working tree
- A current-tree live Qwen bench investigation

- Replacement of the host operating system
- Kernel confinement of the resident mind process
- Guest agents that load a second copy of the local model
- A full graphical desktop such as GNOME or a window manager
- Booting Debian or the 4B mind on a Flipper Zero
- A live Flipper hardware check when no Flipper is attached
- A live Raspberry Pi or x86_64 ISO boot check. The rebuilt ARM64 ISO booted in QEMU on this Mac
- A live public SMTP send. Internet mail is implemented. A local SMTP sink received a letter on 23 Dec 2026. The public inbox check is in [Test](TEST.md#live-smtp)
- A live Wi-Fi join onto a real network. Host list worked on 23 Dec 2026. A missing network is refused. This Mac was not associated with Wi-Fi during the check. The live check is in [Test](TEST.md#real-wi-fi-join)
- An interactive user shell. Unconfined `script.run` is implemented
- A2A or ACP streaming, and cancel of a turn that is still running. This cut finishes the turn before it replies
- Per-caller event streams. Owner events remain the shared stream
- Booting Useless OS on a Flipper Zero
- Live Flipper USB HID typing while the Flipper USB CLI is open
- A distinct live NFC card-write command beyond presenting a `.nfc` file
- Remote or phone-based trusted source
- A/B vault slots
- Owner recovery hardware
- Pi image rebuild and Pi boot for this later cut. Disk was 18 GiB free after the ARM64 ISO rebuilds. The Pi boot check is in [Test](TEST.md#pi-boot)
- An x86_64 ISO rebuild and x86_64 ISO boot for this later cut. The ISO boot check is in [Test](TEST.md#iso-boot)
- A live vault-encryption boot on ISO or Pi. The live ARM64 ISO serial login refused an empty root password, and the live overlay would not keep vault state across reboot

## Security notes for this experiment

The body trusts the local user who can run `useless` and read `owner.key`. Anyone who can read that key can sign a new bundle.

The mind is not yet isolated by a guest kernel. Confinement is the action API and path checks. In Docker, the container is the machine boundary for this cut.

Guest `guest-serve` processes are ordinary processes. `guest.kill` signals the stored pid only when that pid still belongs to the named guest.

`bundle.sig` is verified at boot and `llm-update`. Later actions trust the vault copy and re-check the vault model hash. Vault tampering of prompt or policy after boot is outside the current checks.

Path checks reject symlinks and extra hard links at lookup time. A later replacement of that path before the open is outside the current checks.
