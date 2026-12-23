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
- Console and web ASCII banner, bigger-LLM notice, and live USB or device-connect notices
- Desktop jobs through the console and web viewer: browse a page, use the camera, show pictures, take a screenshot, list sound devices, play a workspace sound, use the clipboard, copy files to and from a removable disk the body lists, and browse workspace files. `browse.open` also opens a real browser when the machine can show one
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
- Web console for the owning agent, with a Codex-style terminal layout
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
- Local mail, calendar, speech stubs, Wi-Fi stubs, vault lock and unlock, caller authentication on the CLI, and a peer list

## Not implemented

- Replacement of the host operating system
- Kernel confinement of the resident mind process
- Guest agents that load a second copy of the local model
- A full graphical desktop such as GNOME or a window manager
- Booting Debian or the 4B mind on a Flipper Zero
- A live Flipper hardware check when no Flipper is attached
- A live Raspberry Pi, ARM64 ISO, or x86_64 ISO boot check
- Internet email. Local device mail is implemented
- A live Wi-Fi join when the machine has no NetworkManager and no `wifi.stub`
- Live speech recognition when no recorder or recognizer is installed
- An interactive user shell. Unconfined `script.run` is implemented
- Booting Useless OS on a Flipper Zero
- Live Flipper USB HID typing while the Flipper USB CLI is open
- A distinct live NFC card-write command beyond presenting a `.nfc` file
- Remote or phone-based trusted source
- A/B vault slots
- Owner recovery hardware
- A live peer check against a second running device
- A live vault-encryption boot on ISO or Pi
- A live caller-authentication check on the web page
- A web page login form. The backend can require `/api/login` and a Bearer token. The current page does not collect the passphrase
- NetworkManager in the Docker image and the ISO. The Pi image installs it
- A rebuild of the Docker image, ISO, or Pi image for the capacity, SQLite, script, and later-world cut

## Security notes for this experiment

The body trusts the local user who can run `useless` and read `owner.key`. Anyone who can read that key can sign a new bundle.

The mind is not yet isolated by a guest kernel. Confinement is the action API and path checks. In Docker, the container is the machine boundary for this cut.

Guest `guest-serve` processes are ordinary processes. `guest.kill` signals the stored pid only when that pid still belongs to the named guest.

`bundle.sig` is verified at boot and `llm-update`. Later actions trust the vault copy and re-check the vault model hash. Vault tampering of prompt or policy after boot is outside the current checks.

Path checks reject symlinks and extra hard links at lookup time. A later replacement of that path before the open is outside the current checks.
