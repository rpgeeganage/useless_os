# CLI and action catalog

[Useless OS](../README.md) · [Docs](INDEX.md) · [First boot](LEARN.md) · [Permissions](POLICY.md) · [Skills](SKILLS.md)

**Use `intend` for a prompt and `do` for a specific operation.** A host stub echoes a prompt. A direct action such as `do file.read run-27.log` reads an actual file in the active workspace.

[Commands](#commands) · [Package decisions](#package-decisions) · [Action arguments](#do) · [Agent jobs](#agent-jobs) · [Output](#action-output) · [Exit codes](#exit-codes)

From the repository root, run `cargo build --locked` once. The examples use `target/debug/useless`. An installed appliance uses `useless`. Place global flags **before** the command.

```text
useless [--home DIR] [--trusted DIR] COMMAND
useless [--home DIR] do ACTION [TARGET] [--text TEXT]
```

| Flag | Default | Meaning |
| --- | --- | --- |
| `--home` | `var` | Device state. Use the same home for the whole session. |
| `--trusted` | `trusted` | Signing inputs for `init`. Later commands use the path in `config.json`. |

## Commands

| Command | When to use it |
| --- | --- |
| `init` | Create a key, sign the inputs and pin their directory. Refuses an initialized home. Run once per [private input copy](TRUSTED_SOURCE.md). |
| `sign` | Review first. This replaces the signature on the pinned inputs and prints `signed <hash>`. |
| `boot` | Verify and install a generation. Look for `booted` or `recovered` and check the hash. A failure may stop boot. |
| `status` | Show the installed bundle hash. Inspect `mind/recovery.json` for the boot decision. |
| `application COMMAND` | A local provisioning agent can [export or import a signed application](FACTORY_HOWTOS.md#move-a-verified-application) with a pinned source and separate verification. |
| `eval COMMAND` | [Local evaluation](ONLINE_EVAL.md) of real work. Use `eval enable` to opt in, `eval report --since 7d` to inspect outcomes and `eval disable` to stop collection. Manage separate [evaluator tokens](EVAL_API.md) with `eval grant NAME`, `eval grants` and `eval revoke NAME`. |
| `self-model` | Same as `do self.read`, subject to policy. |
| `llm-status` | Show the installed driver, model and hashes. See [readiness](LLM.md#readiness) for the live process. |
| `llm-update` | Stage a newly signed model pack, health-check it, run a disposable `self.read`, then activate. A failed candidate leaves the previous generation. Changes to prompt, policy or skills require `boot`. |
| `enroll [CALLER...]` | [Local enrollment](DOCKER.md#enroll-bench-callers). First use requires a passphrase. Prints `name:token` for each caller. Reissuing a name rotates that token. |
| `enroll --revoke NAME` | Local revoke. Removes one named caller without adding `caller.revoke` to the bench allow list. |
| `pair approve NAME` | Approve a [setup request](AGENT_SETUP.md#approve-on-the-device) on a booted, authenticated home. Requires `--device ID --expires-at UNIX_SECONDS --caller-sha256 HEX`. Optional `--eval-self-export-sha256 HEX` grants read and export for this enrollment after `eval enable`. A conflicting credential stops approval. |
| `owner` | Start the resident owner on a private Unix socket. The normal clients can start it on demand. |
| `console` | Open the owner prompt. Enter `quit` or `exit` to leave. When enrolled, enter the caller passphrase at the prompt. |
| `web [--listen HOST:PORT]` | Serve the web console and agent APIs. The flag overrides `USELESS_WEB_LISTEN`, then the host default is `127.0.0.1:8787`. |
| `acp` | Speak newline-delimited JSON-RPC on stdio under the remote model restrictions. |
| `intend "PROMPT"` | Request one owner turn with history. |
| `do ACTION [TARGET] [--text TEXT]` | Submit a typed action. No model turn is needed to select it. |
| `guest-serve NAME` | Internal guest process started by the runtime. |
| `pending` | Inspect the current local package decision as JSON. |
| `approve ID` | Claim a matching pending package request once and attempt installation. |
| `reject ID` | Refuse the matching package request. |

### Package decisions

An owner-chat request for `pkg.install` can return `approval_required` with a `pending_id`. In the [development demo](LEARN.md#1-what-this-os-is), inspect the record from a separate terminal with the same `DEMO` path.

```sh
target/debug/useless --home "$DEMO/home" pending
```

Review the package with `do pkg.search NAME` and check the source separately. The pending record's version field is a placeholder in this implementation. It does not verify a specific Debian version. Choose **one** of `approve ID` or `reject ID` with the printed ID. A claim expires after 120 seconds. Boot invalidates pending decisions. Installation can still fail after a claim.

Other actions can return `approval_required` without a pending ID. The package commands cannot authorize those. Local `do pkg.install` takes the direct operator path.

### do

These tables describe the development policy's action names. The [bench list](POLICY.md#bench-and-development) is much shorter. A dash means the argument is unused. Availability depends on [caller, origin and policy](POLICY.md), hardware and capacity. Never paste a real credential into a shell command or transcript.

#### Identity, model and skills

| Action | Target | `--text` | Effect |
| --- | --- | --- | --- |
| `self.read` | — | — | Returns and writes the self-model |
| `prompt.read` | — | — | Returns vault prompt text if policy allows reading `prompt` |
| `llm.read` | — | — | Returns driver, model name, hashes, and redacted provider status |
| `llm.configure` | — | JSON with mode, endpoint, model | Sets the [provider](LLM.md#configure-remote). Supply keys separately. Named clients cannot change it. |
| `llm.probe` | — | — | Calls the configured provider with a disposable prompt |
| `mind.ask` | — | user text | Requests a direct completion from the selected driver. |
| `mind.enhance` | — | hard task | Development operator can request external assistance with a configured key. |
| `skill.list` | — | — | Returns the skill catalog of `name` and `description` |
| `skill.read` | skill name | — | Returns one vault `SKILL.md` |

#### Files and directories

| Action | Target | `--text` | Effect |
| --- | --- | --- | --- |
| `file.read` | relative workspace path | — | Reads a workspace file |
| `file.write` | relative workspace path | file contents, default empty | Creates or writes a file. Model requests to overwrite an existing file require approval. |
| `file.append` | relative workspace path | text to add | Appends to a workspace file |
| `file.delete` | relative workspace path | — | Deletes a workspace file |
| `file.copy` | source path | destination path | Copies a workspace file |
| `file.move` | source path | destination path | Moves a workspace file |
| `file.find` | search text | — | Finds workspace names that contain the text |
| `file.download` | http or https URL | optional workspace name | Downloads a file into the workspace if the host is allowed |
| `file.stat` | relative workspace path | — | Returns file or folder kind, size, and modified time |
| `file.pack` | folder path | archive name | Packs a workspace folder into a `.tar.gz` archive |
| `file.unpack` | archive path | optional destination folder | Unpacks a workspace archive after rejecting links and escaping paths |
| `dir.pwd` | — | — | Prints the session directory, `/` at home |
| `dir.list` | optional path | — | Lists names in the session directory or the given path |
| `dir.chdir` | path, `home`, or `~` | — | Changes the session directory inside the workspace |
| `dir.make` | path | — | Creates a workspace folder |
| `dir.delete` | path | — | Deletes an empty workspace folder |
| `dir.copy` | folder path | destination folder | Copies a workspace folder and its contents |

#### Network and machine facts

| Action | Target | `--text` | Effect |
| --- | --- | --- | --- |
| `net.fetch` | http or https URL | — | Fetches the URL with `curl` if the host is allowed. Browse and download also keep cookies in `mind/cookies.txt` |
| `net.status` | — | — | Returns hostname, default-route flag, and interface states |
| `net.conn` | — | — | Returns current network connections when the host exposes them |
| `svc.list` | — | — | Returns machine services when systemd is available |
| `svc.status` | service name | — | Returns whether that service is active |
| `user.list` | — | — | Returns user names and ids |
| `sys.log` | optional count | — | Returns recent machine log lines |
| `time.read` | — | — | Returns Unix time and UTC |
| `health.read` | — | — | Returns hostname, OS, load, CPU count, memory, and uptime when the host exposes them |
| `disk.read` | optional folder | — | Returns filesystem free space and workspace or folder size |
| `proc.list` | — | — | Returns the body role, guest records, and machine processes |
| `log.read` | optional count | — | Returns recent audit lines |

#### Packages, credentials and guests

| Action | Target | `--text` | Effect |
| --- | --- | --- | --- |
| `pkg.search` | package name | — | Looks up a Debian package and returns version, sources, and download URIs |
| `pkg.install` | package name | — | Package-manager privileges required. Review [package decisions](#package-decisions). |
| `secret.ask` | `frontier`, `wifi`, `vault`, `auth`, or `smtp` | — | Direct hidden prompt. Defaults to `frontier`. Keep the value out of chat. |
| `secret.store` | `wifi` or `smtp` | secret value | A2C only. Named callers need provisioning. |
| `secret.status` | — | — | JSON flags for stored secrets. Values are never returned |
| `guest.spawn` / `guest.build` | guest name | job text | Builds a guest agent and starts `guest-serve` |
| `guest.tell` | guest name | message | Asks a running guest to do work and returns its reply |
| `guest.list` | — | — | Returns guest records |
| `guest.kill` | guest name | — | Sends `SIGTERM` only if the stored pid is still that guest |

#### Agent runtime deployments

| Action | Target | `--text` | Effect |
| --- | --- | --- | --- |
| `agent.deploy` | deployment name | manifest JSON | Starts a staged `agent` or local `service` executable without a shell. Optional `architecture` must match the host. |
| `agent.list` | — | — | Lists deployment records |
| `agent.status` | deployment name | — | Returns deployment state and pid |
| `agent.stop` | deployment name | — | Sends `SIGTERM` to the recorded runtime |
| `agent.restart` | deployment name | — | Restarts the saved manifest |
| `agent.remove` | deployment name | — | Stops and removes the deployment record |
| `factory.metrics` | None | Optional [history and target JSON](FACTORY_APPLICATIONS.md#measure-outcomes) | [Read caller gauges](FACTORY_HOWTOS.md#export-factory-metrics) without job identifiers or payloads |
| `factory.negotiate` | Optional program | Optional objective JSON | List approved programs, check readiness or simulate an objective |
| `factory.objective` | Fresh operation | JSON with `program`, `program_sha256`, `goal`, optional `files` by pipeline, `constraints` and `deploy` | [Coordinate verified changes](FACTORY_AUTONOMY.md) |
| `factory.progress` | Optional operation | Optional `documentation` or `{"wait_seconds":20}` | Read a result or the current caller's history and releases |
| `factory.memory` | Pipeline or program | Optional decision text or `{"program":true}` for program history | Add a decision or inspect the last eight records |
| `factory.schedule` | Program | `start`, `stop`, `prune`, `status` or [lifecycle command with pin](FACTORY_APPLICATIONS.md#start-with-the-agent-api) | Control approved maintenance and application availability |
| `factory.rollout` | Fresh operation | JSON with `program` and `op` | Check, advance, roll back or invoke a release |
| `factory.onboard` | [Task slug](../src/factory/tasks.json), default `first-run` | Optional JSON with `isolation`, `program`, `pipeline` or `event` | [Check task readiness](SOFTWARE_FACTORY.md#check-one-task) as the caller without submitting |
| `factory.discover` | — | — | List [approved workflows](FACTORY_WORKFLOWS.md), requirements, writable paths, budgets and caller publication eligibility |
| `factory.resume` | job name | — | Recheck a saved candidate when the interrupted job reports `resumable` |
| `factory.execute` | job name | JSON with `pipeline`, `goal` and optional `files` and `renames` | Propose a change and run independent checks against a pinned project |
| `factory.event` | job name | JSON with `pipeline`, `event` and `signal` | Diagnose a configured incident and propose a verified change. Publication is blocked. |
| `factory.artifacts` | job name | `manifest` (default), `files`, `patch` or `sbom` | Read a signed, verified result for this enrollment |
| `factory.publish` | job name | Exact `artifact_sha256` | Request a scoped Git branch or draft pull request for a verified `factory.execute` job |
| `factory.solve` | job name | JSON with `goal`, `tests`, `expect` and optional `input` | [Generate and check Python](SOFTWARE_FACTORY.md#ask-for-an-implementation) with at most one repair |
| `factory.prepare` | job name | JSON with `repo`, `revision`, optional `build`, `subdir` and `isolation` | [Check the runtime and draft a pinned workflow](FACTORY_OPERATIONS.md#prepare-a-project) |
| `factory.submit` | job name | JSON with `source`, `task` and optional `expect` | [Build, test, run and clean up](SOFTWARE_FACTORY.md#delegate-one-job) in the configured sandbox |
| `sandbox.run` | job name | JSON with `python` and optional `input`, `tests` and `expect` | Run Python in a fresh sandbox when enabled |
| `factory.status` | job name | Optional original request JSON | Read progress, results and cleanup. With original input require `request_matches` equal to true. |
| `factory.jobs` | — | — | List up to 32 recently updated jobs for this caller |
| `factory.monitor` | — | — | Direct operator only. [Inspect activity](GUIDE.md#monitor-the-factory) across enrollments |
| `factory.intervene` | ID from monitor | `cancel` or `cleanup` | Direct operator only. Request the operation offered for this job |
| `factory.cancel` | Job or objective name | Empty for a job, `objective` for the group | Request cancellation between stages or retry cleanup |
| `sandbox.status` | optional name | — | Check the selected Docker, gVisor, Kata or OpenShell runtime or a [managed build](SOFTWARE_FACTORY.md) |
| `sandbox.create` | project name | — | Allocate a fresh sandbox under the device policy |
| `factory.build` | project name | source JSON | Stage a pinned repository and build inside its sandbox |
| `factory.test` | project name | — | Test the built project before installation |
| `sandbox.remove` | project name | — | Retire this enrollment’s uninstalled environment |
| `factory.plan` | optional agent name | optional source JSON | Ask for installation instructions or check a [role or worker](SOFTWARE_FACTORY.md) |
| `factory.install` | agent name | source JSON | Register a role or approved worker for this caller |
| `factory.list` | — | — | List this caller’s installed agents |
| `factory.run` | agent name | task text | Execute a worker or prepare an A2A role message |
| `factory.remove` | agent name | — | Remove this caller’s registration |
| `agent.logs` | deployment name | `stdout` or `stderr` | Reads captured runtime output |

#### Companion and device events

| Action | Target | `--text` | Effect |
| --- | --- | --- | --- |
| `flipper.list` | — | — | Lists USB and Bluetooth Flipper devices |
| `flipper.status` | — | — | Returns Flipper device, power, and Bluetooth facts |
| `flipper.storage` | optional `/ext` or `/int` path | — | Lists Flipper storage |
| `flipper.gpio` | pin name | `read`, `in`, `out`, `set 0`, or `set 1` | Reads or sets one Flipper GPIO pin |
| `flipper.nfc.read` | — | — | Scans an NFC tag with the Flipper |
| `flipper.nfc.write` | Flipper `.nfc` path | `emulate` or `write` | Presents a `.nfc` file from the Flipper field. Live `write` and `emulate` both use that present path |
| `flipper.ir` | `rx` or `tx` | send text when target is `tx` | Receives or sends infrared |
| `flipper.subghz` | `rx` or `tx` | frequency or Flipper file path | Receives or sends Sub-GHz from a saved Flipper file |
| `flipper.hid` | — | text to type | Accepts a short string for Flipper USB HID. The stub types it. A live Flipper with USB CLI open returns `sent: false` and asks to switch to USB HID |
| `flipper.console` | `show`, `press`, or `read` | prompt or button | Stores the remote prompt in `mind/flipper-console.json`. A live show also dumps Flipper buttons |
| `usb.list` | — | — | Lists USB and companion devices. |
| `event.list` | — | — | Lists recorded attach, detach, and network notices |

#### Desktop and media

| Action | Target | `--text` | Effect |
| --- | --- | --- | --- |
| `browse.open` | URL or site name | — | Normalizes a site name such as `google` to `https`, fetches title, text, and links for the mind, renders the page on this device, and sets the viewer. It does not open the operator desktop browser |
| `cam.list` | — | — | Lists cameras |
| `cam.snap` | optional camera name | — | Saves a JPEG under `workspace/camera/` |
| `media.show` | workspace image path | — | Shows a workspace image in the viewer |
| `screen.snap` | — | — | Saves a screenshot under `workspace/screen/` |
| `audio.list` | — | — | Lists sound devices |
| `audio.play` | workspace sound path | — | Plays a workspace sound |
| `clip.read` | — | — | Reads the clipboard |
| `clip.write` | — | clipboard text | Writes the clipboard |

#### Facts, reminders and patrol

| Action | Target | `--text` | Effect |
| --- | --- | --- | --- |
| `world.read` | optional fact name | — | Reads one world fact or the whole world |
| `world.write` | fact name | fact text | Stores a durable world fact |
| `world.find` | search text | — | Finds world facts by name or text |
| `world.forget` | fact name | — | Deletes one world fact |
| `world.backup` | — | — | Packs the workspace into `backups/backup-<unix>.tar.gz` |
| `gap.record` | missing job | what was tried | Records a job the catalog cannot do |
| `remind.set` | reminder name | time then message | Sets a reminder. Time is Unix, minutes, or `10s`, `5m`, `1h` |
| `remind.list` | — | — | Lists reminders |
| `remind.cancel` | reminder name | — | Cancels a reminder |
| `patrol.read` | — | — | Returns the latest sentinel patrol |
| `media.list` | — | — | Lists removable disks the body can see |
| `media.copy_in` | `disk/path` | workspace destination | Copies from a removable disk into the workspace |
| `media.copy_out` | workspace path | `disk/path` | Copies from the workspace onto a removable disk |
| `watch.set` | guest name, or empty to clear | — | Names a guest as the watcher. Notices are logged. The body does not start a guest turn |
| `watch.read` | — | — | Returns the watch guest and recent watch notices |

#### Capacity, memory and local programs

| Action | Target | `--text` | Effect |
| --- | --- | --- | --- |
| `capacity.read` | — | — | Returns the current [capacity and settings](FEATURES.md), limits and job slots |
| `memory.read` | optional memory name | — | Reads one SQLite memory or the whole memory list |
| `memory.write` | memory name | memory text | Stores agent memory in SQLite |
| `memory.find` | search text | — | Finds memories by name or text |
| `memory.forget` | memory name | — | Deletes one memory |
| `script.run` | workspace script or `inline` | command or script args | Direct local operator only. Runs an unconfined user process. |
| `code.write` | `.py` or `.js` file | program text | Direct local operator only. Writes a program into the workspace. |
| `code.run` | `.py` or `.js` file | optional args | Direct local operator only. Applies platform-specific write restrictions. |

#### Calendar, mail and connectivity

| Action | Target | `--text` | Effect |
| --- | --- | --- | --- |
| `calendar.add` | event name | time then title | Adds a calendar event |
| `calendar.list` | — | — | Lists calendar events |
| `calendar.cancel` | event name | — | Cancels a calendar event |
| `mail.setup` | SMTP host, or `smtp://` / `smtps://` URL | user and from address | Stores internet mail settings |
| `mail.status` | — | — | Reports SMTP host, user, from address, and whether a password is stored |
| `mail.send` | recipient | subject and body | Sends local device mail, or internet mail when the recipient contains `@` |
| `mail.list` | — | — | Lists local mail |
| `mail.read` | mail id | — | Reads one local message |
| `mail.delete` | mail id | — | Deletes one local message |
| `wifi.list` | — | — | Lists Wi-Fi networks |
| `wifi.join` | network name | — | Joins a Wi-Fi network |
| `wifi.status` | — | — | Reports the Wi-Fi manager, current network, and whether a passphrase is stored |
| `speech.speak` | — | words to say | Speaks a short message |
| `speech.listen` | — | — | Listens for a short phrase |

#### Memory lock, authentication and peers

| Action | Target | `--text` | Effect |
| --- | --- | --- | --- |
| `crypt.enable` | — | — | Seals the owner memory database. |
| `crypt.status` | — | — | Reports the owner memory lock configuration. |
| `crypt.unlock` | — | — | Unlocks the owner memory database. |
| `auth.enable` | — | — | Turns caller authentication on |
| `auth.status` | — | — | Reports caller authentication |
| `caller.add` | caller name | — | Issues or rotates a caller token after authentication is enabled. |
| `caller.list` | — | — | Lists caller names |
| `caller.revoke` | caller name | — | Revokes a caller token |
| `peer.add` | peer name | http or https address | Adds a peer device |
| `peer.list` | — | — | Lists peer devices |
| `peer.scan` | — | — | Lists Useless OS devices advertised on the local network |
| `peer.ping` | peer name | — | Checks a peer device |
| `peer.login` | peer name | peer passphrase | Logs into a peer as a named caller and stores that caller token |
| `peer.tell` | peer name | prompt | Requests a peer turn using the stored credential. |
| `peer.status` | peer name | — | Reads a peer hello |

### Agent jobs

These development actions come from [agentjob.rs](../src/agentjob.rs). For a JSON argument, pass one quoted string to `--text`. Start with a simulation in a booted development home.

```sh
target/debug/useless --home "$DEMO/home" do job.preview \
  --text '[{"action":"file.write","path":"report.txt","text":"checked"}]'
```

Inspect the preview ID. The preview stores a plan and leaves the report unwritten. A separate grant is required to apply it. The current apply handler targets `report.txt`.

| Action | Target | `--text` and result |
| --- | --- | --- |
| `observe.read` | Run ID | Page options such as `{"after_seq":0,"limit":20}`. Returns observations and coverage. |
| `observe.eval` | Run ID | Optional rule JSON in `--text`. Evaluate the observed sequence against the supplied rule, or a taught rule when `--text` is omitted. Insufficient training can yield `Unknown`. |
| `run.compare` | Reference run ID | Candidate run ID. Compare recorded samples. |
| `question.ask` | Question ID | JSON with `event_a`, `event_b` and Unix `expires_at`. |
| `question.read` | Question ID | Read the question after processing events. |
| `question.cancel` | Question ID | Cancel the caller's question. |
| `bind.register` | Device alias | Optional recipient. Defaults to the actor. |
| `bind.arrive` | Alias | Check arrival against device events. |
| `bind.ack` | Alias | JSON with `arrival_id` and `cursor`. |
| `job.preview` | — | JSON array of planned actions. Returns a simulated preview. |
| `job.apply` | Preview ID | Optional matching content. Check the decision and read back the file. |
| `job.decision` | Decision ID | Retrieve the caller's recorded decision. |
| `receipt.read` | Request ID | Look up the receipt for a runtime request. |
| `job.replay` | Run ID | `gap` or `move_detach` edits a replay of the samples. |
| `fixture.save` | — | JSON with `claim`, `camera_at` and `disk_at`. Save a local correction fixture. |
| `mind.audition` | — | Simulated comparison with `current_latency`, `candidate_latency` and `writes_report`. |
| `watch.bind` | Watch ID | Register a watch. |
| `watch.status` | — | Read watch state. |
| `watch.revoke` | Watch ID | Revoke a watch. |
| `job.submit` | Operation ID | Payload for the resumable job record. |
| `capacity.survive` | — | Simulate resource loss with optional `ram_kb`, `disk_free` and `model`. |
| `job.classify` | Optional run ID | Classify available run evidence. Inspect the simulation flag. |
| `job.compat` | — | Compatibility assessment. Accepts `version`, `has_media`, `example_ok` and `refusal_ok`. |
| `upgrade.rank` | — | JSON such as `{"candidate":["camera"]}` ranks candidates against recorded gaps. |
| `support.ask` | Peer ID | Inspect the local support decision and grant limits. |
| `value.report` | — | JSON with baseline, verified work and costs. Supplied figures are estimates. |
| `fact.choose` | — | JSON with `candidates` and evidence flags for a fact decision. |
| `statement.open` | Statement ID | JSON with `batch`, `original` and `status`. |
| `statement.apply` | Statement ID | JSON with `batch`, `evidence_id` and `late`. |
| `statement.poll` | Statement ID | Numeric cursor to read subsequent changes. |
| `handover.offer` | Recipient actor ID | Create an offer and return its handover ID. |
| `handover.accept` | Handover ID | Accept as the intended recipient. |
| `guest.replace` | Optional `rollback` | Evaluate labeled runs. `revoke` withholds the switch grant. |
| `batch.ask` | Peer ID | JSON with `batch_ref`, `request_id` and `expiry`. Uses a local peer fixture. |
| `guest.summary` | Guest ID | Inspect guest status and history summary. |
| `boot.recovery` | — | Read the last boot recovery outcome. |

`watch.rehearse` is a separate opt-in handler. Neither default development policy grants it.

## Action output

<details>
<summary>Look up representative success messages and JSON responses</summary>

| Action | Success stdout |
|---|---|
| `self.read` | Pretty-printed self-model JSON |
| `prompt.read` | Vault prompt text |
| `llm.read` | Pretty-printed LLM state JSON, including redacted provider status |
| `llm.configure` | Redacted provider status JSON |
| `llm.probe` | Probe result JSON. The key is never returned |
| `mind.ask` | Driver reply text |
| `file.read` | File contents |
| `file.write` | `wrote <relative-path>` |
| `skill.list` | Agent Skills catalog of `name` and `description` |
| `skill.read` | Full vault `SKILL.md` |
| `time.read` | Pretty-printed time JSON |
| `health.read` | Pretty-printed health JSON |
| `disk.read` | Pretty-printed disk JSON |
| `net.status` | Pretty-printed network JSON |
| `net.conn` | Pretty-printed connection JSON |
| `svc.list` | Pretty-printed service JSON |
| `svc.status` | Pretty-printed service state JSON |
| `user.list` | Pretty-printed user JSON |
| `sys.log` | Recent machine log lines |
| `proc.list` | Pretty-printed process JSON |
| `log.read` | Recent audit lines |
| `file.stat` | Pretty-printed file JSON |
| `file.download` | `saved <name>` |
| `dir.copy` | `copied <folder> to <destination>` |
| `file.pack` | `packed <folder> to <archive>` |
| `file.unpack` | `unpacked <archive> to <folder>` |
| `pkg.search` | Pretty-printed package preview JSON |
| `pkg.install` | Pretty-printed package preview JSON after install |
| `secret.ask` | `frontier key stored`, `wifi passphrase stored`, `vault passphrase stored`, `caller passphrase stored`, or `smtp password stored` |
| `auth.status` | `caller authentication is on` or `caller authentication is off`. First boot is off. There is no factory passphrase |
| `secret.store` | `wifi passphrase stored` or `smtp password stored`. The value is never printed |
| `secret.status` | JSON flags for stored secrets. Values are never printed |
| `guest.spawn` / `guest.build` | `built <name> pid <pid>` |
| `guest.tell` | Guest reply text |
| `guest.list` | Pretty-printed guest JSON |
| `guest.kill` | `killed <name>` |
| `agent.deploy` | `deployed <name> pid <pid>` or `prepared <name>` |
| `agent.list` | Pretty-printed deployment JSON |
| `agent.status` | Pretty-printed deployment state JSON |
| `agent.stop` | `stopped <name>` |
| `agent.restart` | `restarted <name> pid <pid>` |
| `agent.remove` | `removed <name>` |
| `factory.metrics` | `observed_ms` and numeric `gauges` from recent scoped jobs and operations |
| `factory.negotiate` | Program names or readiness, isolation, blockers, resources and digest |
| `factory.objective`, `factory.rollout`, `factory.progress` | Operation state and timeline or caller history with release health and trends |
| `factory.memory`, `factory.schedule` | Recent project notes or maintenance state |
| `factory.onboard` | JSON with `ready`, `blocked`, `missing_actions`, `backend`, `isolation`, `pipeline`, `next` and task inputs |
| `factory.discover` | JSON with `pipelines`, `tier`, `parallel_jobs`, `queue_capacity`, `backend` and `limited` |
| `factory.resume` | Queued or terminal report for the original job with `resume_count` |
| `factory.execute` | Job report with `verification`, `attempt` and, on success, `artifact_sha256` |
| `factory.event` | Workflow report including a plan when diagnosis succeeded |
| `factory.artifacts` | Signed payload and public key, changed files, unified diff or CycloneDX file inventory |
| `factory.publish` | Publication receipt with branch and commit or pull request details |
| `factory.solve` | Job report with attempt count and `solution` source on success |
| `factory.prepare` | Job report with `preparation`, builder, blockers, source digest and draft pipeline when detected. Read it with `factory.status`. |
| `factory.submit` | JSON job report. Direct CLI waits for the result. Service calls normally return `queued`. |
| `sandbox.run` | Same job report as `factory.submit` |
| `factory.status` | JSON with `status`, `stage`, `steps`, `verified`, `cleanup` and any output or error |
| `factory.jobs` | JSON with windowed [analytics](FACTORY_OPERATIONS.md#observe-and-validate) when nonempty and a `jobs` array of recent summaries including backend, isolation and [attention codes](FACTORY_HOWTOS.md#follow-a-job-across-stages) |
| `factory.monitor` | Up to 64 recent job summaries, registrations, default runtime, `can_check_routes`, dashboard links and available interventions |
| `factory.intervene` | Job ID and `cancellation_requested` or `cleanup_confirmed` |
| `factory.cancel` | `cancellation_requested` or a terminal job report |
| `sandbox.status` | Runtime connectivity, backend and opt-ins or managed project phase and source digest |
| `sandbox.create` | JSON with provisioning outcome and next step |
| `factory.build` | JSON with build result, source digest and bounded output |
| `factory.test` | JSON with `passed` or `failed` and bounded output |
| `sandbox.remove` | JSON with `removing` or `removed` |
| `factory.plan` | JSON with source instructions, readiness or a reason to stop |
| `factory.install` | JSON with installation status and next action |
| `factory.list` | JSON with an `agents` array |
| `factory.run` | Worker status and output or a `delegation_required` message |
| `factory.remove` | JSON with `removed` and the name |
| `agent.logs` | Captured stdout or stderr text |
| `flipper.list` | Pretty-printed Flipper device JSON |
| `flipper.status` | Pretty-printed Flipper status JSON |
| `flipper.storage` | Pretty-printed Flipper storage JSON |
| `flipper.gpio` | Pretty-printed GPIO JSON |
| `flipper.nfc.read` | Pretty-printed NFC scan JSON |
| `flipper.nfc.write` | NFC presentation response |
| `flipper.ir` | Pretty-printed IR JSON |
| `flipper.subghz` | Pretty-printed Sub-GHz JSON |
| `flipper.hid` | Pretty-printed HID JSON |
| `flipper.console` | Pretty-printed Flipper console JSON |
| `usb.list` | Pretty-printed USB and Flipper device JSON |
| `event.list` | Pretty-printed device-event JSON |
| `browse.open` | Pretty-printed page JSON with title, text, and links. Renders the page on this device and streams that view to the web console |
| `cam.list` | Pretty-printed camera JSON |
| `cam.snap` | `saved camera/snap-<time>.jpg` |
| `media.show` | `showing <path>` |
| `screen.snap` | `saved screen/snap-<time>.png` |
| `audio.list` | Pretty-printed sound-device JSON |
| `audio.play` | `played <path>` |
| `clip.read` | Clipboard text |
| `clip.write` | `wrote the clipboard` |
| `world.write` | `remembered <name>` |
| `capacity.read` | Pretty-printed capacity JSON |
| `memory.write` | `remembered <name>` |
| `script.run` | Script stdout and stderr, or `script finished` |
| `calendar.add` | `calendar <name> due at <unix>` |
| `code.write` | `wrote <file>` |
| `code.run` | Program stdout and stderr, or `code finished` |
| `mail.setup` | `internet mail is ready for <from>` |
| `mail.status` | Pretty-printed SMTP JSON. The password is never included |
| `mail.send` | `sent <id> to <recipient>`, or `sent internet mail to <recipient>` |
| `wifi.join` | `joined <name>` |
| `wifi.status` | Pretty-printed Wi-Fi JSON. The passphrase is never included |
| `speech.speak` | `spoke <text>` |
| `crypt.enable` | `vault encryption is on` |
| `crypt.unlock` | `vault unlocked` |
| `auth.enable` | `caller authentication is on` |
| `caller.add` | `caller <name> token <token>` |
| `caller.revoke` | `revoked caller <name>` |
| `caller.list` | Pretty-printed caller name list |
| `peer.add` | `added peer <name>` |
| `peer.scan` | Pretty-printed LAN beacon list |
| `peer.ping` | `peer <name> is reachable` |

</details>

## Help

```sh
cargo run --locked -- --help
cargo run --locked -- help
cargo run --locked -- do --help
```

`-h` and `--help` print help and exit 0.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | Command succeeded, or help was printed |
| 1 | Runtime command failed. The error is printed to stderr |
| 2 | CLI parse error, for example a flag placed after the subcommand |
