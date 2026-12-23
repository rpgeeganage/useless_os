# How Useless OS works

This document describes the current Useless OS working tree in full. If a behavior is not listed here, this tree does not implement it. The published tag `v0.0.3` is a different cut.

The first job is a bench investigation: an agent asks why a test failed and retrieves a report backed by the log. The bench profile lives in `profiles/bench`. The development profile remains the default signed host and image policy. A signed bench image is UNRUN.

A cold-start map is in [Learn Useless OS](LEARN.md). Operator steps are in [How to use Useless OS](GUIDE.md). Parts and boot order are in [Architecture](architecture.md). Controlling pages for limits, tests, policy, state, the pilot, and release HOLD are [Limits](LIMITS.md), [Test](TEST.md), [Policy](POLICY.md), [State](STATE.md), [Pilot](PILOT.md), and [Release readiness](RELEASE_READINESS.md).

## 1. What Useless OS is

Useless OS is a CLI appliance. The device exists to run one owning agent. Underneath, the machine remains a normal Debian OS. User requirements are handled in user land: the mind, skills, and typed body actions.

| Role | In this cut | Privilege |
|---|---|---|
| Body | The `useless` binary and the files under the home directory | Holds the owner key, vault, policy gate, LLM driver, guests, and audit log |
| Mind | The resident owning agent. Console, web, and `intend` are surfaces of that owner | Can request typed actions only |
| Model | A verified local weights file, or a frontier endpoint when configured | Turns language into an intent or answers `mind.ask`. It cannot change policy or drivers |

The operator can use the CLI console or the web console. The shipped test image is Debian 13 in Docker, with `llama.cpp` and a Qwen3 4B GGUF. The cut can also build an ARM64 ISO, an x86_64 ISO, and a Raspberry Pi image.

Guest agents are natural-language programs owned by the body. Each guest has a name, a job, a folder, a reduced policy, and durable history.

## 2. Design rules this cut enforces

1. Prompt, policy, skills, LLM manifest, and model enter only from the pinned trusted directory.
2. The trusted bundle must carry a valid Ed25519 signature from the owner key.
3. Boot fails closed if the signature, policy, driver, or model hash is missing or wrong.
4. After boot, mind actions run against the installed vault, not against live edits in the trusted directory.
5. The mind cannot write the vault, the policy, the prompt, the owner key, the driver, or the model through the action API.
6. Filesystem actions stay inside the workspace.
7. Network default is deny. `net.fetch` runs only for `http` or `https` when `network.allow` contains the host or `*`.
8. The body can build a guest agent up to the policy maximum, run that guest, and kill it.
9. The mind can ask the loaded driver. Only the owner can update the LLM, and only from the trusted directory after a new signature.
10. Console, web, and `intend` send each user line to the resident owner as a prompt. The body does not parse that language. The agent may request gated actions. Language is not authority.
11. Every gated action writes an audit line.
12. Skills are advice. They follow the Agent Skills standard. The agent loads them. The body does not match user phrases to skills.
13. A frontier API key is captured by the body. The mind never receives the key.
14. The signed driver is the local mind. Frontier setup does not replace it. The local mind may request `mind.enhance` for hard work.
15. Linux facts such as time, memory, disk, network state, processes, services, connections, users, and logs enter through typed body actions. The mind does not run host tools for those jobs.
15a. An attached Flipper Zero is a companion device. The body finds it over USB or Bluetooth and runs typed Flipper actions. The mind does not receive the Flipper CLI. The Flipper does not boot Debian or the local 4B mind.
16. Package requests use the normal OS package manager. The body shows the trusted Debian source before install. Unknown download sites are refused.
17. One owner process holds conversation history and runs one turn at a time. A caller waits up to 15 minutes for that turn, including the first local-model start.
18. After boot, a previous vault is copied to `vault.prev`.
19. The owner patrols disk, memory, the local model, guests, and due reminders, and writes notices into the same event stream as device attach.
20. World facts, reminders, gaps, backups, removable-disk copies, clipboard, and sound play stay typed body actions. There is still no interactive shell.
21. Boot ranks features as essential, good to have, and nice to have. If RAM, CPU, or disk is short, later ranks stay off and the console says which features are limited.
22. Agent memory lives in SQLite. Owner and each guest have a database. JSON world files remain a readable mirror.
23. `script.run` runs an unconfined user-land script. The console still does not become a shell.
24. Later world jobs are typed actions: local and internet mail, calendar, speech, Wi-Fi join, vault encryption, caller authentication, and peer devices.
25. If no skill covers a job, the mind can write and run Python 3 or JavaScript in the workspace. That jail blocks system writes.
26. External agents can call the owning mind over A2A and ACP, and can call typed body actions over A2C. Those doors do not give a shell, `script.run`, or owner rights. A2A and ACP use the guest subset minus `script.run`. A2C uses that same guest list, minus `script.run`, plus Wi-Fi and SMTP config.

## 3. Repository layout

| Path | Role |
|---|---|
| `trusted/prompt.md` | Mind prompt in the host trusted source |
| `trusted/policy.json` | Deterministic policy in the host trusted source |
| `trusted/llm.json` | Signed driver and model manifest |
| `trusted/skills/<name>/SKILL.md` | Signed Agent Skills pack |
| `trusted/models/stub.weights` | Tiny host-test weights |
| `trusted/bundle.sig` | Hex Ed25519 signature written by `init` or `sign` |
| `src/` | Rust body |
| `image/` | Docker appliance files, ISO and Pi builders, and the cached GGUF |
| `web/` | Owning-agent web console |
| `var/` | Host device state created by `init` and `boot` |
| `docs/` | This documentation, including the operator guide |
| `tests/runtime.rs` | Integration tests |

`var/`, `target/`, `image/cache/`, `*.key`, and `*.gguf` are gitignored. `trusted/bundle.sig` is created locally by `init` or `sign`.

## 4. Lifecycle

### 4.1 `init`

`useless init` does this:

1. Creates the home layout.
2. Refuses to continue if `config.json` already exists.
3. Generates an Ed25519 owner keypair.
4. Writes the private key to `owner.key` with mode `0600` on Unix.
5. Resolves `--trusted` to an absolute path by joining a relative value to the current working directory. The path is not canonicalized.
6. Loads prompt, policy, skills, `llm.json`, and the model file. It checks the model SHA-256 and that policy allows the named driver.
7. Signs the bundle and writes `bundle.sig`.
8. Writes `config.json` with the pinned trusted directory and the owner public key.

After `init`, later `sign`, `boot`, and `llm-update` commands read the trusted directory from `config.json`.

### 4.2 `sign`

`useless sign` reloads the owner key and the pinned trusted directory, re-verifies the model hash, recomputes the bundle hash, and overwrites `bundle.sig`.

Signing does not install the new bundle. `boot` or `llm-update` does that.

### 4.3 `boot`

`useless boot` does this:

1. Ensures the home layout exists.
2. Loads `config.json` and the owner public key.
3. Reads and verifies prompt, policy, skills, `llm.json`, model hash, and signature.
4. Checks that the named driver is registered. If the driver is `llama.cpp`, the body also requires the `llama-cli` binary.
5. Writes the verified prompt, policy, skills, and `llm.json` into the vault.
6. Copies the verified model bytes into the vault and checks the copied hash.
7. Writes `bundle.hash`, `llm.json` state, and `booted`.
8. Measures RAM, CPU, and free disk, writes `mind/capacity.json`, and unlocks the vault when encryption is on and a passphrase is available.
9. Writes the self-model.

If a vault already exists, boot copies it to `vault.prev` before installing the new vault. If verification fails, boot returns an error. A previous vault may still be present from an earlier boot.

Actions refuse to run until `booted` exists.

### 4.4 `llm-update`

`useless llm-update` is an owner command. It is not a mind action.

1. Requires init and a previous boot.
2. Loads the current vault bundle.
3. Re-verifies the trusted directory signature, policy, driver, and model hash.
4. Refuses if the trusted prompt hash, policy hash, or skills hash differs from the vault. Those changes require `boot`.
5. Installs the new vault `llm.json` and model.
6. Updates `bundle.hash`.

A mind request cannot call this path.

### 4.5 Actions

After boot, the mind uses `useless do <action> [target] [--text ...]` or `useless console`.

The body:

1. Rejects the call if `config.json` is missing: device is not initialized.
2. Rejects the call if `booted` is missing: device is not booted.
3. Loads the vault bundle, including a fresh model-hash check.
4. Rejects the call if the action is not in `policy.actions`.
5. Rejects the call if the boot capacity rank has limited that action.
6. Dispatches the action.
7. Appends an audit record.
8. Prints the result or exits non-zero.

If the capacity rank limited the action, the error starts with `limited on this machine`.

`useless self-model` is the same as `useless do self.read`.
`useless status` prints the vault bundle hash after boot.
`useless llm-status` prints the vault driver, model name, and hashes.

## 5. Bundle hash and signature

The body hashes raw file bytes. It does not normalize JSON before hashing.

```text
prompt_hash  = SHA-256(prompt.md bytes)
policy_hash  = SHA-256(policy.json bytes)
llm_hash     = SHA-256(llm.json bytes)
model_hash   = SHA-256(model file bytes)
skills_blob  = for each file in each skill directory, sorted by relative path:
               relative path || 0x00 || file bytes || 0x00
skills_hash  = SHA-256(skills_blob)
bundle_hash  = SHA-256(prompt.md bytes || 0x00 || policy.json bytes || 0x00 || llm.json bytes || 0x00 || skills_blob)
signature    = Ed25519_sign(owner_private_key, bundle_hash ASCII hex)
```

A skill is a directory `skills/<name>/` with a required `SKILL.md`. That file starts with YAML frontmatter. `name` and `description` are required. `name` must match the directory. Optional fields are `license`, `compatibility`, `metadata`, and `allowed-tools`. Boot rejects a pack that does not meet those rules.

`llm.json` contains the expected `model.sha256`. Boot and update fail if the model file does not match that value.

The signature file contains the hex encoding of the 64-byte signature.

## 6. Policy gate

Default host policy allows the `stub`, `llama.cpp`, and `openai` drivers. The Docker image policy allows `llama.cpp` and `openai`. Host and image policy allow `*` fetch hosts in this experiment. Test policy keeps `network.allow` empty.

Allowed default actions:

| Action | Target | Text | Effect |
|---|---|---|---|
| `self.read` | unused | unused | Returns and writes the self-model |
| `prompt.read` | unused | unused | Returns vault prompt text if policy allows reading `prompt` |
| `llm.read` | unused | unused | Returns driver, model name, and hashes |
| `mind.ask` | unused | user text | Sends the vault prompt and user text to the loaded local driver |
| `mind.enhance` | unused | hard task | Calls the frontier driver only when a key is stored. The local mind stays in charge. The frontier system prompt includes the Agent Skills catalog |
| `file.read` | relative path | unused | Reads a workspace file |
| `file.write` | relative path | file contents | Writes a workspace file and prints `wrote <relative-path>` |
| `file.append` | relative path | text | Appends to a workspace file |
| `file.delete` | relative path | unused | Deletes a workspace file |
| `file.copy` | source path | destination path | Copies a workspace file |
| `file.move` | source path | destination path | Moves a workspace file |
| `file.find` | search text | unused | Finds workspace names that contain the text |
| `file.download` | http or https URL | optional workspace name | Downloads a file into the workspace if the host is allowed |
| `file.stat` | relative path | unused | Returns file or folder kind, size, and modified time |
| `file.pack` | folder path | archive name | Packs a workspace folder into a `.tar.gz` archive |
| `file.unpack` | archive path | optional destination folder | Unpacks a workspace archive after rejecting links and escaping paths |
| `dir.pwd` | unused | unused | Prints the session directory, `/` at home |
| `dir.list` | optional path | unused | Lists names in the session directory or the given path |
| `dir.chdir` | path, `home`, or `~` | unused | Changes the session directory inside the workspace |
| `dir.make` | path | unused | Creates a workspace folder |
| `dir.delete` | path | unused | Deletes an empty workspace folder |
| `dir.copy` | folder path | destination folder | Copies a workspace folder and its contents |
| `skill.list` | unused | unused | Returns the skill catalog of `name` and `description` |
| `skill.read` | skill name | unused | Returns one vault `SKILL.md` |
| `secret.ask` | `frontier`, `wifi`, `vault`, `auth`, or `smtp` | unused | Captures a secret without returning it. Default target is `frontier`. First boot stores none of these secrets. During a turn the owner waits for the console or web form |
| `secret.store` | `wifi` or `smtp` | secret value | Stores a Wi-Fi or SMTP secret for a remote A2C agent. The value is never returned. Chat uses `secret.ask` |
| `secret.status` | unused | unused | JSON flags for stored secrets. Values are never returned |
| `net.fetch` | http or https URL | unused | Fetches the URL with `curl` if the host is allowed. Browse and download also keep cookies in `mind/cookies.txt` |
| `net.status` | unused | unused | Returns hostname, default-route flag, and interface states |
| `net.conn` | unused | unused | Returns current network connections when the host exposes them |
| `svc.list` | unused | unused | Returns machine services when systemd is available |
| `svc.status` | service name | unused | Returns whether that service is active |
| `user.list` | unused | unused | Returns user names and ids. Guests are denied |
| `sys.log` | optional count, default 20, max 50 | unused | Returns recent machine log lines. Guests are denied |
| `time.read` | unused | unused | Returns Unix time and UTC |
| `health.read` | unused | unused | Returns hostname, OS, load, CPU count, memory, and uptime when the host exposes them |
| `disk.read` | optional folder | unused | Returns filesystem free space and workspace or folder size |
| `proc.list` | unused | unused | Returns the body role, guest records, and machine processes |
| `log.read` | optional count, default 20, max 50 | unused | Returns recent audit lines. Guests are denied |
| `pkg.search` | package name | unused | Looks up a Debian package and returns version, sources, and download URIs |
| `pkg.install` | package name | unused | Installs a package only from a trusted Debian archive and returns the same preview |
| `guest.spawn` / `guest.build` | guest name | job text | Builds a guest agent and starts `guest-serve` |
| `guest.tell` | guest name | message | Asks a running guest to do work and returns its reply |
| `guest.list` | unused | unused | Returns guest records |
| `guest.kill` | guest name | unused | Sends `SIGTERM` only if the stored pid is still that guest |
| `flipper.list` | unused | unused | Lists USB and Bluetooth Flipper devices. Guests are denied |
| `flipper.status` | unused | unused | Returns Flipper device, power, and Bluetooth facts. Guests are denied |
| `flipper.storage` | optional `/ext` or `/int` path | unused | Lists Flipper storage. Guests are denied |
| `flipper.gpio` | pin name | `read`, `in`, `out`, `set 0`, or `set 1` | Reads or sets one Flipper GPIO pin. Guests are denied |
| `flipper.nfc.read` | unused | unused | Scans an NFC tag with the Flipper. Guests are denied |
| `flipper.nfc.write` | Flipper `.nfc` path | `emulate` or `write` | Presents a `.nfc` file from the Flipper field. Live `write` and `emulate` both use that present path. Guests are denied |
| `flipper.ir` | `rx` or `tx` | IR send text when target is `tx` | Receives or sends infrared. Guests are denied |
| `flipper.subghz` | `rx` or `tx` | frequency for `rx`, Flipper file path for `tx` | Receives or sends Sub-GHz from a saved Flipper file. Guests are denied |
| `flipper.hid` | unused | text to type | Accepts a short string for Flipper USB HID. The stub types it. A live Flipper with USB CLI open returns `sent: false` and asks to switch to USB HID. Guests are denied |
| `flipper.console` | `show`, `press`, or `read` | prompt or button | Stores the remote prompt in `mind/flipper-console.json`. A live show also dumps Flipper buttons. Guests are denied |
| `usb.list` | unused | unused | Lists USB and Flipper devices. Guests are denied |
| `event.list` | unused | unused | Lists recorded attach, detach, and network notices. Guests are denied |
| `browse.open` | URL or site name | unused | Normalizes a site name such as `google` to `https`, fetches title, text, and links for the mind, renders the page on this device, and sets the viewer. It does not open the operator desktop browser |
| `cam.list` | unused | unused | Lists cameras. Guests are denied |
| `cam.snap` | optional camera name | unused | Saves a JPEG under `workspace/camera/`. Guests are denied |
| `media.show` | workspace image path | unused | Shows a workspace image in the viewer |
| `screen.snap` | unused | unused | Saves a screenshot under `workspace/screen/`. Guests are denied |
| `audio.list` | unused | unused | Lists sound devices. Guests are denied |
| `audio.play` | workspace sound path | unused | Plays a workspace sound. Guests are denied |
| `clip.read` | unused | unused | Reads the clipboard. Guests are denied |
| `clip.write` | unused | clipboard text | Writes the clipboard. Guests are denied |
| `world.read` | optional fact name | unused | Reads one world fact or the whole world |
| `world.write` | fact name | fact text | Stores a durable world fact |
| `world.find` | search text | unused | Finds world facts by name or text |
| `world.forget` | fact name | unused | Deletes one world fact |
| `world.backup` | unused | unused | Packs the workspace into `backups/backup-<unix>.tar.gz`. Guests are denied |
| `gap.record` | missing job | what was tried | Records a job the catalog cannot do. Guests are denied |
| `remind.set` | reminder name | time then message | Sets a reminder. Time is Unix, minutes, or `10s`, `5m`, `1h` |
| `remind.list` | unused | unused | Lists reminders |
| `remind.cancel` | reminder name | unused | Cancels a reminder |
| `patrol.read` | unused | unused | Returns the latest sentinel patrol. Guests are denied |
| `media.list` | unused | unused | Lists removable disks the body can see. Guests are denied |
| `media.copy_in` | `disk/path` | workspace destination | Copies from a removable disk into the workspace. Guests are denied |
| `media.copy_out` | workspace path | `disk/path` | Copies from the workspace onto a removable disk. Guests are denied |
| `watch.set` | guest name, or empty to clear | unused | Names a guest as the watcher. Notices are logged. The body does not start a guest turn. Guests are denied |
| `watch.read` | unused | unused | Returns the watch guest and recent watch notices. Guests are denied |
| `capacity.read` | unused | unused | Returns the boot capacity rank, limited features, and the user notice |
| `memory.read` | optional memory name | unused | Reads one SQLite memory or the whole memory list |
| `memory.write` | memory name | memory text | Stores agent memory in SQLite |
| `memory.find` | search text | unused | Finds memories by name or text |
| `memory.forget` | memory name | unused | Deletes one memory |
| `script.run` | workspace script or `inline` | command or args | Runs an unconfined user-land script. The console is still not a shell |
| `code.write` | `.py` or `.js` file | program text | Writes a user-land program in the workspace |
| `code.run` | `.py` or `.js` file | optional args | Runs that program in the user-land jail |
| `calendar.add` | event name | time then title | Adds a calendar event |
| `calendar.list` | unused | unused | Lists calendar events |
| `calendar.cancel` | event name | unused | Cancels a calendar event |
| `mail.setup` | SMTP host, or `smtp://` / `smtps://` URL | user and from address | Stores internet mail settings. Guests are denied |
| `mail.status` | unused | unused | Reports SMTP host, user, from address, and whether a password is stored. Guests are denied |
| `mail.send` | recipient | subject and body | Sends local device mail, or internet mail when the recipient contains `@` |
| `mail.list` | unused | unused | Lists local mail |
| `mail.read` | mail id | unused | Reads one local message |
| `mail.delete` | mail id | unused | Deletes one local message |
| `wifi.list` | unused | unused | Lists Wi-Fi networks. Guests are denied |
| `wifi.join` | network name | unused | Joins a Wi-Fi network. Guests are denied |
| `wifi.status` | unused | unused | Reports the Wi-Fi manager, current network, and whether a passphrase is stored. Guests are denied |
| `speech.speak` | unused | words to say | Speaks a short message. Guests are denied |
| `speech.listen` | unused | unused | Listens for a short phrase. Guests are denied |
| `crypt.enable` | unused | unused | Turns vault encryption on. Guests are denied |
| `crypt.status` | unused | unused | Reports vault encryption. Guests are denied |
| `crypt.unlock` | unused | unused | Unlocks the vault. Guests are denied |
| `auth.enable` | unused | unused | Turns caller authentication on. Guests are denied |
| `auth.status` | unused | unused | Reports caller authentication. Guests are denied |
| `caller.add` | caller name | unused | Issues a caller token. Guests are denied |
| `caller.list` | unused | unused | Lists caller names. Guests are denied |
| `caller.revoke` | caller name | unused | Revokes a caller token. Guests are denied |
| `peer.add` | peer name | http or https address | Adds a peer device. Guests are denied |
| `peer.list` | unused | unused | Lists peer devices. Guests are denied |
| `peer.scan` | unused | unused | Lists Useless OS devices advertised on the local network. Guests are denied |
| `peer.ping` | peer name | unused | Checks a peer device. Guests are denied |
| `peer.login` | peer name | peer passphrase | Logs into a peer as a named caller and stores that caller token. Guests are denied |
| `peer.tell` | peer name | prompt | Sends a prompt to a peer owning mind over A2A, with `/api/turn` as the older fallback. Guests are denied |
| `peer.status` | peer name | unused | Reads a peer hello. Guests are denied |

Any other action name is denied, including `network.connect`. If the denied name is a skill in the vault, the body says it is a skill and asks for `skill.read`.

Boot measures RAM, CPU count, and free disk. Essential features always stay on, including caller authentication. Good-to-have features need at least 2 GiB RAM. Nice-to-have features need at least 6 GiB RAM and 2 CPUs. If free disk is under 256 MiB, backup, download, and speech stay off. The console and web page tell the user which features are limited.

A public web listener advertises itself on UDP port 8789. `peer.scan` lists those beacons. `peer.login` sends the peer passphrase and a caller name derived from this hostname. The stored token is that caller token, not the peer operator web token. `peer.tell` sends the prompt as an A2A `SendMessage` and falls back to `/api/turn` for an older peer.

### Resident owner

`useless owner` is the resident owning agent. It requires boot. It starts a localhost listener, writes `owner.pid` and `owner.port`, then loads the local model. Console, web, and `intend` can ping the owner while that load is still running. A turn waits until the owner writes `mind/model.ready`. After the model is ready, the owner restores guest processes that were not stopped, starts the device watch and patrol, and writes the self-model. If the signed driver is `llama.cpp` and `llama-server` is installed, the owner starts that server against the vault model and keeps it loaded. Patrol never takes the model lock.

Console, web, `intend`, A2A send, and ACP prompt attach to the owner. If the owner is not running, those commands start it. One turn runs at a time. History is stored in `mind/history.jsonl`. The model sees a trimmed working set: a short summary of older lines plus the last 12 history lines. Each body result is capped at 2000 characters. An owner turn and the wait for `mind/model.ready` time out after 900 seconds. The stub JSON loop still stops after 300 seconds.

### Agent console

`useless console` is the device terminal. It prints the Useless OS ASCII banner, says whether a bigger LLM is connected, names any features limited by capacity, and asks about any device that is already attached. If caller authentication is on, the console asks for the passphrase first. Each line except `quit` or `exit` is the user prompt for the owning agent. The owner watches USB, removable disks, network links, and Flipper attach or detach. A new USB, disk, or Flipper prints `There is a connected device: <name>. Do you want me to show them?` on the open console. The body does not parse the user's answer. The next line still goes to the owning mind.

`useless intend "<prompt>"` sends one user prompt to the owner and uses the owner's history.

The body does not parse the user language. The loop does this:

1. Send the prompt, plus earlier console turns, to the loaded driver. The system prompt includes `USELESS_AGENT`, the vault prompt, and the Agent Skills catalog of `name` and `description`. A skill name is not a body action. The agent then reads one full `SKILL.md` with `skill.read` when a skill matches.
2. The local signed mind always handles the turn. Frontier is never an automatic fallback and never replaces the main model.
3. Host tests keep the stub driver and its JSON reply loop. The stub does not call tools.
4. On `llama.cpp` and `openai`, Rig runs the mind loop. Body actions are native tools. Tool names replace `.` with `_`, so `file.copy` is `file_copy`. Policy still decides whether a tool runs.
5. `llama-server` starts with `--jinja` so the local mind can use those tools.
6. Repeat until the agent replies or ten body actions or turns have run.

Home is the workspace root. File and directory targets are resolved from the session cwd, then confined.

The console is not a shell. The mind may still ask the body for `script.run`. That action starts `/bin/sh` in user land. A named script must stay inside the workspace. An inline command is unconfined after it starts.

`code.write` and `code.run` are the missing-job path. They accept only Python 3 and JavaScript. The program runs in user land. On macOS the body uses `sandbox-exec`. On Linux it uses Landlock writes confined to the workspace. If Landlock is missing, as in some Docker kernels, the body uses a user namespace and remounts the root read-only except for the workspace. The program cannot write outside the workspace or change the system.

`useless web` serves the same agent loop in a browser. Talk is the home surface: a monospace transcript, a status line, and a bottom `>` prompt. Desktop, Files, Features, Agents, and Device are tabs. On a wide screen Talk stays visible and the selected tool opens beside it. On a narrow screen the tabs replace each other, and Talk is first. The page shows the bigger-LLM notice, the capacity notice when features are limited, and connected-device notices in the Talk transcript. Features lists every capacity feature as on or off. Agents shows the A2A, ACP, and A2C channel, the public card, LAN advertise state, and issued caller names. After authentication is on, the operator can issue a caller token from that tab. The token is shown once. Clicking a caller name revokes that token. User lines appear as `> text`. Agent replies appear as plain terminal text. Device events are polled and drawn in the Talk transcript while the user keeps chatting. The page sends each line to the owning agent. The body still does not parse that language and does not start a shell. `quit` and `exit` do not close the web console.

This cut has no factory caller passphrase. On localhost, first boot leaves authentication off. A web listener that is not localhost requires authentication immediately, even before `auth.enable`. Protected paths then return 401 until a passphrase is stored and authentication is on. To set the first passphrase, capture it with `secret.ask auth` or `USELESS_AUTH_PASSPHRASE`, then run `auth.enable`. Those actions stay available on a smaller machine, because a public web listener requires them. ISO and Pi operators set that passphrase on the tty1 console. A Docker web container can unlock with `docker exec` after start.

If caller authentication is required, the web page asks for the passphrase before the console opens. The page posts that passphrase to `/api/login`. A correct passphrase sets a `useless_web` HttpOnly cookie and returns an operator token. Later API calls send the cookie. A caller can also send `Authorization: Bearer <token>`. `POST /api/login` with a `caller` name issues a separate caller token after the passphrase checks out. `caller.add` does the same from the body. Caller tokens live in `secrets/callers.json`. A2A and ACP turns from a caller token are also written to `mind/callers/<name>/history.jsonl`. These paths stay public so discovery and login still work: `/`, the static page assets including `/logo.svg`, `/api/hello`, `/api/login`, and `/.well-known/agent-card.json`. `/api/hello` and the A2A card report `auth_required`. The card also names the model, driver, and capacity notice. A wrong passphrase stays on the login form. Local `do`, `intend`, and stdio `acp` do not ask for that passphrase.

External agents use three doors on the same web listener, plus `useless acp` on stdio:

| Door | Path | Caller gets |
|---|---|---|
| A2A | `GET /.well-known/agent-card.json` and `POST /a2a` | A task for the owning mind. The signed skill catalog is on the card |
| ACP | `useless acp` or `POST /acp` | One editor session with the owning mind. No terminal capability |
| A2C | `POST /a2c` and `GET /a2c/tools` | Typed body actions from a reduced list |

The A2A card stays public so discovery works. `/api/agent` serves the same card and follows the current web auth rule. The other protocol paths also follow that rule. A2A is version `1.0`. `POST /a2a` accepts `SendMessage`, `GetTask`, `ListTasks`, and `CancelTask`, plus `message/send`, `tasks/get`, `tasks/list`, and `tasks/cancel`. A JSON body with `message` and no `method` is treated as send. This cut finishes the owner turn before it replies, then stores the task under `mind/a2a/` with the creating caller. `GetTask`, `ListTasks`, and `CancelTask` hide another caller's task. The operator token can see every task. `CancelTask` refuses a finished task. ACP is version `1`. Methods are `initialize`, `authenticate`, `session/new`, `session/prompt`, and `session/cancel`. ACP advertises no terminal and no MCP. Session ids are stored under `mind/acp/` with the creating caller. `session/prompt` and `session/cancel` require that session. A caller cannot use another caller's session. `session/cancel` is refused while the owner is busy, because this cut finishes the turn before it replies. A2A `SendMessage` and ACP `session/prompt` share the same one-turn owner lock as `/api/turn`, and they run under the remote mind list. `GetTask`, `ListTasks`, `CancelTask`, and non-prompt ACP methods skip that lock.

A2C is the body door, version `0.2.0`. A remote brain sends `HANDSHAKE` and receives `HANDSHAKE_ACK` with typed tools. `GET /a2c/tools` returns the same list. `ACTION` runs `args.target` and `args.text` through the same gate, capacity rank, and audit log as `do`, after a reduced-list check. The reduced list starts from the guest action list, drops `script.run`, and adds `wifi.list`, `wifi.join`, `wifi.status`, `mail.setup`, `mail.status`, `secret.store`, and `secret.status`. Jailed `code.write` and `code.run` stay on that list. `shell`, `script.run`, and any undeclared tool return `TOOL_NOT_FOUND`. The signed policy is consent for this cut. There is no interactive approval UI. Remote callers cannot change policy, read secret values, install packages, or kill the owner. Another agent configures Wi-Fi and SMTP on this door. Chat uses `secret.ask`.

The Desktop tab has the viewer. Browse opens a policy-checked page, stores title, text, and links in `mind/view.json`, and streams device frames from `/api/browse/frame`. Camera shows live frames from `workspace/camera/live.jpg`. Files lists the workspace. Pictures and screenshots appear in the Desktop viewer. A new browse, camera, or screen result opens the Desktop tab. The CLI reports the same jobs as text and saved paths. If Chromium or Chrome is missing, the viewer shows the extracted page text.

Web library choice: ttyd, gotty, wetty, and just-bash expose or emulate a shell. This cut draws the Talk-first tabbed console in the page itself. The backend remains the agent turn API.

### Package rules

The machine underneath is a normal Debian OS. A package request stays in user land:

1. `pkg.search` looks up a plain package name with the OS package manager.
2. The body returns version, sources, and download URIs.
3. The source must be a configured Debian archive such as `deb.debian.org`.
4. `pkg.install` runs `apt-get` only after that preview is trusted.
5. A guest cannot search or install packages.
6. Unknown download sites are refused. The mind does not ask the user to run a shell command.

### Path rules

`file.read` and `file.write` accept only a relative path inside the workspace. Absolute paths, `..`, root components, any symlink on the walked path, and any file with more than one hard link are rejected.

The model path in `llm.json` uses the same confinement against the trusted directory and the vault.

### LLM rules

`mind.ask` requires non-empty `--text` after trimming whitespace. The body loads the vault driver and vault model. The driver name must still be allowed by vault policy.

The host default driver is `stub`. The Docker image driver is `llama.cpp`. When the owner has started `llama-server`, the driver calls that local server. If the server is not running, the driver falls back to `llama-cli` and reads the `Assistant:` section of the output file.

### Guest rules

A guest name is required. The name cannot be empty and cannot contain `/` or `..`.

`guest.build` writes the guest prompt and reduced policy, creates `workspace/agents/<name>/`, and starts `useless guest-serve <name>`. `guest.tell` runs one guest turn in that guest's folder and appends the guest history. Delegated `script.run` and `code.run` stay off. Direct local `do script.run` and `do code.run` still follow the signed development policy. A guest `mail.send` can send internet mail only when the owner already stored SMTP settings and the SMTP password. A guest cannot run `mail.setup`, build agents, tell agents, store secrets, search or install packages, read the device log, read the machine log, list users, control a Flipper, use Wi-Fi, speech, vault encryption, caller authentication, peers, or kill guests. One model runs at a time. After an owner start, guests that were not stopped are revived. Named callers do not inherit operator routes.

### Secrets and caller authentication

`secret.ask` stores one of `frontier`, `wifi`, `vault`, `auth`, or `smtp`. It never prints the value. During a console or web turn the owner writes `mind/secret.pending` and waits. The console or Talk form captures the value into `mind/secret.reply`. `useless do secret.ask` on a terminal hides the typed line. On a pipe, `USELESS_FRONTIER_KEY` is used only for the `frontier` target. Otherwise the body reads one stdin line. A remote agent uses `secret.store` for `wifi` or `smtp`.

| Secret file | Written by | Used by |
|---|---|---|
| `secrets/frontier.key` | `secret.ask frontier` | `mind.enhance` and frontier readiness |
| `secrets/wifi.key` | `secret.ask wifi` or A2C `secret.store wifi` | `wifi.join` |
| `secrets/vault.key` | `secret.ask vault` | `crypt.enable` and `crypt.unlock`, unless `USELESS_VAULT_PASSPHRASE` is set |
| `secrets/auth.pass` | `secret.ask auth` | `auth.enable`, unless `USELESS_AUTH_PASSPHRASE` is set |
| `secrets/auth.hash` | `auth.enable` | Caller check. Presence means authentication is on |
| `secrets/smtp.pass` | `secret.ask smtp` or A2C `secret.store smtp` | Internet `mail.send` |
| `secrets/smtp.json` | `mail.setup` | SMTP host, user, and from address |

First boot creates none of these files. `auth.status` is `caller authentication is off`. `crypt.status` is `vault encryption is off`. `secret.status` reports which secrets are stored. It never returns a value.

### Environment variables

| Variable | Role |
|---|---|
| `USELESS_HOME` | Image and service state directory. The CLI still defaults to `--home var` |
| `USELESS_TRUSTED` | Image trusted directory used by the entrypoint at first `init` |
| `USELESS_WEB_LISTEN` | Web bind address when `--listen` is omitted. Host default is `127.0.0.1:8787`. ISO and Pi set `0.0.0.0:8787` |
| `USELESS_AUTH_PASSPHRASE` | Caller passphrase for `auth.enable` when `secrets/auth.pass` is absent |
| `USELESS_VAULT_PASSPHRASE` | Vault passphrase for encryption enable, unlock, and boot unlock |
| `USELESS_FRONTIER_KEY` | Frontier key. Also used by non-terminal `secret.ask` for every target when set |
| `USELESS_FRONTIER_URL` | Frontier base URL. Default `https://api.openai.com/v1` |
| `USELESS_FRONTIER_MODEL` | Frontier model name. Default `gpt-4.1-mini` |
| `USELESS_LLAMA_BIN` | `llama-cli` path |
| `USELESS_LLAMA_SERVER` | `llama-server` path |
| `USELESS_LLAMA_URL` | Existing llama-server URL |
| `USELESS_WHISPER_MODEL` | Speech recognition model path |
| `USELESS_FLIPPER_STUB` | Force the Flipper stub when set to `1` |
| `USELESS_FLIPPER_PORT` | Flipper serial port |
| `USELESS_BROWSE_LAUNCH` | Set to `0` to keep browse on the stub renderer in tests |
| `USELESS_CHROME` | Chrome or Chromium binary used to render a page on this device |
| `USELESS_CHROME_NO_SANDBOX` | Set to `1` when the device browser must run without the Chrome sandbox |
| `USELESS_BIN` | `useless` binary path used by guests and tests |

## 7. Drivers

Drivers are compiled into the body.

| Driver | Purpose |
|---|---|
| `stub` | Deterministic host and test driver. Reads the stub weights as text. For intent prompts it returns JSON |
| `llama.cpp` | Uses resident `llama-server` when the owner started it, otherwise `llama-cli` |
| `openai` | Calls an OpenAI-compatible `/chat/completions` endpoint |

`llama-cli` is found from `USELESS_LLAMA_BIN`, then `/usr/lib/useless/bin/llama-cli`, then `/usr/local/bin/llama-cli`, then `PATH`. If `USELESS_LLAMA_BIN` is set and missing, lookup fails closed. `llama-server` is found from `USELESS_LLAMA_SERVER`, then `/usr/lib/useless/bin/llama-server`, then `/usr/local/bin/llama-server`, then `PATH`.

The `openai` driver is the frontier enhancement. It needs a frontier key from `secrets/frontier.key` or `USELESS_FRONTIER_KEY`. Optional settings are `USELESS_FRONTIER_URL` default `https://api.openai.com/v1` and `USELESS_FRONTIER_MODEL` default `gpt-4.1-mini`. Boot fails if the signed driver is `openai`. The device mind stays `stub` or `llama.cpp`.

An unknown driver name fails closed at manifest parse.

To replace the model or switch drivers, put the new files in the trusted directory, update `llm.json`, run `sign`, then run `llm-update` if prompt, policy, and skills are unchanged.

## 8. Self-model

`self.read` builds a JSON object with device name, boot flag, prompt hash, policy hash, bundle hash, LLM driver, model name, model hash, skills hash, frontier-ready flag, rights, guests, health, owner-alive flag, resident-model flag, history turn count, free disk, attached devices, world-fact count, open reminders, watch guest, capacity tier, capacity notice, and SQLite memory count. The owner writes this record at start and after each turn.

## 9. Audit log

Each gated action appends one JSON line to `audit.jsonl`. Boot, init, sign, status, llm-status, and llm-update do not write audit lines.

## 10. Failure behavior

| Condition | Result |
|---|---|
| `init` on an already initialized home | Error: device is already initialized |
| `sign`, `boot`, `llm-update`, action, or `status` before init | Error: device is not initialized |
| Action, `status`, `llm-status`, or `llm-update` after init and before boot | Error: device is not booted |
| Missing `prompt.md`, `policy.json`, `llm.json`, or model file | Error: trusted source is missing that file |
| Invalid skill pack | Error: skill pack is invalid |
| Model bytes do not match `llm.json` | Error: llm model hash does not match the signed manifest |
| Driver not in policy | Error: llm driver ... is not allowed by policy |
| Unknown driver | Error: llm driver ... is not registered |
| Edited trusted files without `sign` | Error: bundle signature is invalid |
| `llm-update` after a prompt, policy, or skills change | Error: prompt, policy, or skills changed; boot is required |
| `llama.cpp` selected and `llama-cli` missing | Error: llama.cpp driver binary is not installed |
| Action not in policy | Error: action ... is not allowed |
| Action limited by capacity | Error: limited on this machine: ... |
| Vault locked | Error: vault is locked. Unlock it before memory work. |
| Action name is a vault skill | Error: ... is a skill, not a body action. Request skill.read with that name. |
| Package name is not a plain Debian name | Error: package name is invalid |
| Host has no `apt-get` | Error: the package manager is not available on this machine |
| Package is missing or not from a trusted Debian archive | Search returns a preview with `found` or `trusted` false. Install returns that note and downloads nothing |
| Path escape | Error: path escapes the workspace |
| Fetch host not in `network.allow` | Error: host ... is not allowed |
| Fetch URL is not http or https | Error: url must be http or https |
| Signed driver is `openai` | Error: frontier is an enhancement; the signed mind must stay local |
| `mind.enhance` without a stored key | Error: frontier driver key is not configured |

A successful command exits `0`. A runtime error exits `1`. A CLI parse error exits `2`. Help exits `0`.

## 11. Source map

| File | Responsibility |
|---|---|
| `src/main.rs` | CLI parsing and process exit |
| `src/runtime.rs` | init, sign, boot, llm-update, execute |
| `src/bundle.rs` | load, hash, sign, verify |
| `src/llm.rs` | manifest, model hash, driver registry |
| `src/policy.rs` | parse, validate, allow checks |
| `src/gate.rs` | action dispatch, guests, audit, vault install |
| `src/paths.rs` | workspace and model path confinement |
| `src/console.rs` | Agent console client of the owner |
| `src/web.rs` | Web console HTTP server, owner turn API, and A2A, ACP, and A2C doors |
| `src/caller.rs` | Reduced remote-caller action list, task files, and JSON-RPC helpers |
| `src/a2a.rs` | A2A agent card and task methods |
| `src/acp.rs` | ACP stdio loop and HTTP session methods |
| `src/a2c.rs` | A2C handshake and typed body actions |
| `src/owner.rs` | Resident owner process and localhost queue |
| `src/mind.rs` | Durable history, working-set trim, and observation cap |
| `src/agent.rs` | Agent turn. Stub keeps the JSON loop. Other drivers go through Rig |
| `src/harness.rs` | Rig mind loop. Body actions are the only tools |
| `src/skills.rs` | skill pack load, catalog, and vault install |
| `src/observe.rs` | time, health, disk, network, process, service, user, log, and file facts |
| `src/flipper.rs` | Flipper USB/Bluetooth discovery and typed companion actions |
| `src/events.rs` | USB, disk, network, and Flipper watch, plus event notices |
| `src/desktop.rs` | Browse, camera, pictures, screenshots, sound, and clipboard |
| `src/world.rs` | Durable world facts, gaps, backup, and the watch guest |
| `src/store.rs` | SQLite agent memory, and the calendar, mail, and peer tables |
| `src/capacity.rs` | Boot capacity rank, feature limits, and the user notice |
| `src/script.rs` | Unconfined user-land `script.run` |
| `src/code.rs` | User-land Python 3 and JavaScript write and run |
| `src/jail.rs` | User-land code jail |
| `src/calendar.rs` | Calendar events |
| `src/mail.rs` | Local device mail and internet SMTP mail |
| `src/wifi.rs` | Wi-Fi list, join, and status |
| `src/secret.rs` | Surface secret capture, remote `secret.store`, and secret status |
| `src/speech.rs` | Speech speak and listen |
| `src/crypt.rs` | Vault encryption, lock, and unlock |
| `src/auth.rs` | Caller authentication and per-caller tokens |
| `src/discover.rs` | LAN advertisement and `peer.scan` |
| `src/peer.rs` | Peer list, login, status, ping, and A2A tell |
| `src/remind.rs` | Reminders |
| `src/patrol.rs` | Sentinel patrol of disk, memory, model, guests, due reminders, and due calendar events |
| `src/media.rs` | Removable-disk list and confined copy |
| `src/banner.rs` | Console ASCII art, bigger-LLM notice, and capacity notice |
| `src/archive.rs` | workspace pack and unpack |
| `src/pkg.rs` | Debian package search, source preview, and install |
| `src/guest.rs` | guest-serve loop |
| `src/state.rs` | home paths and JSON state |
| `src/selfmodel.rs` | self-model shape |
| `src/lib.rs` | crate exports |

## 12. Tests

`cargo test --locked --no-fail-fast` runs the stub host suite. The last recorded run on 2026-12-23 against this dirty tree passed: 83 unit, 101 runtime, and 29 web tests. See [Test](TEST.md). Those web tests also cover `/api/features` and `/api/agents`. The tests cover llama reply extraction, history trim, observation cap, UTC formatting, package-name rejection, signature failure, workspace confinement, symlink and hard-link escape, network deny, guest build/tell/kill, guest history, guest package denial, Agent Skills load and read, missing frontmatter, skill name mismatch, a skill name used as a body action, tampered skill signature, everyday file actions, folder copy, download deny, Linux health jobs, the Linux capability slice, Flipper stub actions, guest Flipper denial, Flipper path and pin rejection, stub USB attach notices, guest device-list denial, stub camera snap, device-side browse render, browse deny without an allowed host, guest camera denial, archive escape rejection, package search on the host or Debian, secret status, bad model hash, model symlink escape, `mind.ask`, signed LLM update, update refusal after a prompt change, policy denial of a driver, gated home and list actions, agent turns that do not parse the user prompt, owner history across turns, fetch deny, frontier deny without a key, non-http fetch rejection, world memory, reminders, patrol notices, stub removable-disk copy, clipboard, sound stub, workspace backup, guest world memory, guest patrol and disk denial, SQLite memory, `script.run`, jailed Python and JavaScript, calendar, local and stub internet mail, stub Wi-Fi, stub speech, stub peers, vault lock and unlock, survival capacity limits, a web console stub turn, web caller login, a per-caller token, public-listen authentication, A2A, ACP, and A2C without a shell, remote mind denial of owner jobs, caller-scoped A2A tasks and ACP sessions, stdio ACP `session/update`, and `peer.login` storing a named caller token.

## 13. Docker appliance

See [Docker](DOCKER.md), [Test](TEST.md), and [Image](IMAGE.md). The image ships Debian, `useless`, `llama-cli`, `llama-server`, the signed-at-first-boot trusted files, and the Qwen GGUF. Live SMTP, a real Wi-Fi join, and ISO and Pi boot are documented live checks in [Test](TEST.md#4-live-smtp-real-wi-fi-join-and-iso-and-pi-boot). Host stubs do not prove those checks.
