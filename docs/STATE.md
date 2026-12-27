# Where state lives

[Useless OS](../README.md) · [Docs](INDEX.md) · [Recovery](TRUSTED_SOURCE.md#recovery) · [Docker storage](DOCKER.md#storage-and-cold-start)

**Back up two places.** Device state lives under `--home`. The signing inputs and `bundle.sig` live in the directory pinned by `config.json`. The host defaults to `var/` and `trusted/`. The image uses `/var/lib/useless` and `/usr/lib/useless/trusted`.

## Who owns a file?

When a report seems to disappear, check the enrollment and working directory first. The same relative path can resolve to different files.

| Actor | Workspace relative to the device home | Conversation history |
| --- | --- | --- |
| Local operator | `workspace/` | `mind/history.jsonl` |
| Named protocol caller | `actors/<enrollment-id>/` across A2A, ACP and A2C | Scoped by identity, protocol and session where applicable |
| Unnamed protocol context | `actors/operator-a2a/`, `actors/operator-a2c/` or `actors/stdio/` for ACP | Separate from the local operator conversation |
| Guest | `workspace/agents/<name>/` | `agents/<name>/history.jsonl` |

See [workspace selection](../src/state.rs), [history selection](../src/mind.rs) and [token rotation](POLICY.md#caller-routes). An enrollment ID can outlive a token. Recreating a revoked name gives it a different ID.

## Boot and job records

| Path | Why it matters |
| --- | --- |
| `generations/selector.json`, `current/` and `previous/` under `generations/` | Saved input generations for recovery. Staging directories can contain additional weight copies. |
| `mind/recovery.json` | Attempted and active generations, health, data compatibility and rollback reason |
| `pending/pkg.json` | The local package decision, with its expiry and status |
| `mind/observations.db` | Journal of run observations |
| `evaluation.sqlite3` | Opt-in [online evaluation](ONLINE_EVAL.md) settings, local salt, expiring events, approved cases, change order, opaque ownership tags, [evaluator](EVAL_API.md) token digests and cursor keys. Keep the database and its SQLite side files private. |
| `mind/receipts.jsonl` | Action receipts. Use a request ID for `receipt.read`. |
| `mind/jobs/<task-id>.json` | [A2A output checks](HOW_IT_WORKS.md#check-the-report). May include the retrieved text. Treat this record as private. |
| `mind/remote.usage` | Count of recorded remote calls for the provider budget. |
| `mind/previews/` and `mind/decisions/` | Simulated plans and recorded application decisions |
| `mind/resume/` | Resumable job records and protocol operation IDs |
| `mind/questions/`, `mind/bindings/` and `mind/watches/` | Event questions, device bindings and watch state |
| `mind/statements/` and `mind/handovers/` | Amendments and transfers between actors |
| `mind/fixtures/` and `mind/support/` | Local correction fixtures and support state |

## Files

All paths below are relative to the home. Some appear only after a specific feature runs.

### Trust and installed inputs

| Path | Created by | Contents |
| --- | --- | --- |
| `config.json` | `init` | Pinned trusted directory and owner public key |
| `owner.key` | `init` | Hex Ed25519 private key, mode `0600` on Unix |
| `vault/prompt.md` | `boot` | Verified prompt bytes |
| `vault/policy.json` | `boot` | Verified policy bytes |
| `vault/llm.json` | `boot` / `llm-update` | Verified LLM manifest |
| `vault/skills/<name>/SKILL.md` | `boot` | Verified Agent Skills pack |
| `vault/<model file>` | `boot` / `llm-update` | Verified model bytes |
| `vault/bundle.hash` | `boot` / `llm-update` | Combined bundle hash |
| `llm.json` | `boot` / `llm-update` / `llm.read` | Last loaded driver state |
| `vault.prev/` | `boot` | Backup of the former installed vault. Generation selection uses `generations/`. |
| `self.json` | `self.read` | Last self-model |
| `booted` | `boot` | Installed bundle marker. Check model readiness separately. |

### Processes, requests and history

| Path | Created by | Contents |
| --- | --- | --- |
| `mind/history.jsonl` | Operator turn | Owner history shared by console, web Talk and `intend` |
| `mind/a2a/` | A2A send, get, list, cancel | One JSON task file per A2A task id, including the creating caller |
| `mind/acp/` | ACP `session/new` | One JSON file per ACP session id, including the creating caller |
| `mind/busy` | owner turn | Present while the owner is answering |
| `mind/secret.pending` | Secret exchange | Outstanding request ID and target |
| `mind/secret.reply` | console, web `/api/secret`, or `intend` | One captured secret, mode `0600`. Deleted after the body stores it |
| `mind/llama.url` | owner | Resident llama-server URL |
| `mind/llama.pid` | owner | Resident llama-server pid |
| `mind/model.state` | Model supervisor | Current readiness state followed by an optional reason |
| `owner.pid` | `owner` | Resident owner pid |
| `owner.port` | Owner | Contains `unix` as a startup marker. The socket is normally `o.sock`. |
| `mind/history/v1/<key>.jsonl` | Scoped turns | History selected by actor, channel and session |
| `model.lock` | Model access | Coordinates use of the model |
| `guests.json` | guest actions | Guest name, pid, alive flag, and job |
| `audit.jsonl` | Gate | Structured request and decision records. A write can produce multiple lines. |

### Software factory

| Path | Created by | Contents |
| --- | --- | --- |
| `features.json` | Maintainer | Optional [feature limits](FEATURES.md) in the state root. Re-read at admission and during execution. |
| `factory/pipelines/<name>/factory.yaml` | Maintainer | [Workflow](FACTORY_WORKFLOWS.md) with private cases, file scope, agents, budgets and optional destination. |
| `factory/programs/<name>.json` | Maintainer | Program membership, isolation, health, maintenance, service contracts, budgets and approved history. |
| `factory/templates/` and `factory/pipelines/<name>/recipe.json` | Maintainer | Reviewed workflow controls, pinned source and private cases. The device writes `activation.json` beside a matching recipe. |
| `factory/packs/` and `factory/build-cache/` | Maintainer and factory | Offline manifests bind approved dependency packs. Optional shared build outputs require independent verification. |
| `factory/agents/<name>.json` and `factory/telemetry.json` | Maintainer | Approved remote specialist and OTLP endpoints. Adjacent `.token` files and `factory/github.token` contain service credentials. |
| `factory/outbox/` | Factory | Up to 128 private OTLP delivery records. Each holds filtered signals, the local job path, policy and endpoint fingerprints and retry state. The web service processes due entries. |
| `factory/provenance.key` | Factory | Dedicated private key for signing verified source changes. Back it up securely. |
| `factory/wheels/` | Maintainer | [Offline Python wheels](FACTORY_OPERATIONS.md#restore-offline-dependencies) pinned in the selected runtime. Only store redistributable material here. |
| `factory/runtimes/{docker,openshell,gvisor,kata}.json` | Maintainer | Optional [per-backend profiles](ISOLATION.md#how-routing-works), checked only for explicit requirements. Keep these outside caller workspaces. |
| `factory/runtime.json` | Maintainer | [Selected backend](OPENSHELL.md#prepare-the-device), gateway or local socket, image, approved repositories and opt-ins. |
| `factory/openshell.json` | Maintainer | Legacy OpenShell configuration, read only when `runtime.json` is absent. |
| `factory/interfaces.json` | Maintainer | Optional [dashboard links](GUIDE.md#connect-dashboards). Never store credentials here. |
| `factory/catalog/` and `factory/sources/` | Maintainer | Reviewed prebuilt artifacts and local Git archives. Keep these outside caller workspaces. |
| `factory/installed/<scope>/` | Factory | Role and worker registrations, managed sandbox identity and build state. The scope is `operator` or `caller-<enrollment-id>`. |
| `factory/installed/<scope>/jobs/` | Disposable jobs | Job fingerprints, stage reports, output and passing generated source. Opt-in resumable pipelines also store a private request and candidate during verification. Completion or cancellation removes the candidate. Expired candidates are discarded on inspection. Workflow `.artifact` files contain signed receipts, source patches and inventories. `.published` records the separate Git action. Lease files and cancellation markers support [recovery](SOFTWARE_FACTORY.md#accept-or-recover-the-result). |
| `factory/installed/<scope>/{operations,pending,memory}/` | Controller | Private objective journals, active markers and per-pipeline decisions. Reconnect using the original caller and operation name. |
| `factory/installed/<scope>/{releases,traffic,schedules,budgets}/` | Controller | Current, candidate and previous selections, deduplicated observations, due times, blocked actions and daily reservations. |
| `factory/installed/<scope>/snapshots/<program>/` | Controller | Signed references bind saved workflow, archive and dependency bytes. Retention protects the selected releases. |
| `factory/intake/<program>.json` and `factory/databases/<profile>.url` | Provisioning agent | Preapproved intake rule and private [database connection](FACTORY_APPLICATIONS.md#choose-storage). Exclude profiles from workspaces, packages, prompts and logs. |
| `factory/installed/<scope>/metric-history.json` and `lifecycle/` | Controller | Opt-in numeric history and suspension or retirement decisions. |
| `factory/installed/<scope>/services/<program>.sqlite` | Service | Default local storage. Private records, migration history, active contract and operation receipts. Preserve SQLite sidecar files together. |
| `factory/installed/<scope>/services/<program>.<slot>.backup` | Service | Signed record snapshot bound to caller, program, slot and migration schema. The slot contains private application data. |
| `factory.lock`, `factory-worker-*.lock`, `factory-slot-*.lock` and per-scope `runner.lock` | Factory | File locks limit concurrent mutations and queue depth. A file’s presence alone does not indicate activity. |

Sandbox cleanup leaves the job report on the device. The 32-entry caller list and 64-entry device monitor are display limits. Protect stored results, conversation history, protocol records and backups as potentially sensitive. A restored record does not restore the runtime or restart an interrupted job.

For PostgreSQL or MySQL, take a coordinated database backup too. Archive the selected namespace, service records, migrations, activation and receipts consistently with the controller. Device SQLite files alone omit this data. For a full device backup stop new admissions, pause schedules, allow pending work to finish and stop the web service and other writers. Capture the private device state, signing key, approvals, artifact files and SQLite data as one protected set. Preserve owner-only permissions. Restore into an isolated stopped device and verify identity, runtime pins, policy and service state before resuming. Never run two controllers against a copied enrollment. A [service slot](FACTORY_MATURITY.md#back-up-service-records) replaces only records on the original device. Its 8 MiB limit and the SQLite page limit are separate from the snapshot budget.

A paired controller keeps `pool.sqlite3` and per-enrollment `health-*.sqlite3` under `~/.config/useless-os/controller/` on the client. The first can contain queued requests. The second contains numeric measurements. Protect the directory along with its private profiles.

### Workspaces and memory

| Path | Created by | Contents |
| --- | --- | --- |
| `workspace/` | `init` / `boot` | Local operator files |
| `workspace/agents/<name>/` | `guest.build` | Guest workspace |
| `agents/<name>/` | `guest.build` | Guest prompt, policy, cwd, and history |
| `mind/world.json` | `world.write` | Durable owner world facts, mirrored from SQLite |
| `mind/agent.db` | memory, calendar, mail, peers | Owner SQLite database. Removed while the vault is locked |
| `mind/agent.db.sealed` | `crypt.enable` | Sealed owner database |
| `crypt.on` | `crypt.enable` | Present when vault encryption is on |
| `agents/<name>/world.json` | guest `world.write` | Guest world facts |
| `agents/<name>/agent.db` | guest memory | Guest SQLite database |
| `agents/<name>/reminders.json` | guest `remind.set` | Guest reminders |
| `workspace/backups/` | `world.backup` | Workspace backup archives |
| `workspace/camera/` | `cam.snap` | Camera pictures. Live preview uses `camera/live.jpg` |
| `workspace/screen/` | `screen.snap` | Screenshots |
| `workspace/browse/` | `browse.open` | Saved page notes. Live view uses `browse/live.png` |
| `cwd` | `init` / `dir.chdir` | Session directory relative to the workspace |

### Credentials and configuration

| Path | Created by | Contents |
| --- | --- | --- |
| `secrets/smtp.json` | `mail.setup` | SMTP host, user, and from address |
| `secrets/smtp.pass` | `secret.ask smtp` | SMTP password |
| `secrets/peer.tokens` | `peer.login` | Peer caller tokens |
| `secrets/crypt.salt` | `crypt.enable` | Vault encryption salt |
| `secrets/crypt.check` | `crypt.enable` | Sealed check bytes used by `crypt.unlock` |
| `provider.json` | `llm.configure` | Mode, endpoint, model, timeout and key requirement. See [provider configuration](LLM.md#configure-remote). |
| `secrets/frontier.key` | `secret.ask frontier` or Device password field | Provider key stored separately, mode `0600` |
| `secrets/wifi.key` | `secret.ask` wifi | Wi-Fi passphrase, mode `0600` |
| `secrets/vault.key` | `secret.ask` vault | Vault passphrase, mode `0600` |
| `secrets/auth.pass` | `secret.ask auth` | Temporary enrollment input. Removed by `auth.enable`. |
| `secrets/auth.hash` | `auth.enable` or initial `enroll` | Caller authentication verifier. Its presence enables authentication. |
| `secrets/web.token` | web login | Operator web token |
| `secrets/callers.json` | Token issuance and [pairing](AGENT_SETUP.md) | Enrollment records, ordinary bearer tokens or paired caller fingerprints, labels and provisioning grants. Writers coordinate through `secrets/callers.lock`. |

### Test fixtures

| Path | Created by | Contents |
| --- | --- | --- |
| `mail.stub` | test or host check | Keeps internet mail on the device and writes `mind/mail.outbox` |
| `capacity.stub` | test or host check | Forces RAM, CPU, or disk numbers for capacity ranking |
| `wifi.stub` | test or host check | Stub Wi-Fi network names |
| `speech.stub` | test or host check | Stub speech text |
| `peer.stub` | test or host check | Makes peer ping succeed without a live device |
| `media.stub` | test or host check | Stub removable disk directory |
| `clip.stub` | test or host check | Stub clipboard file |
| `audio.stub` | test or host check | Present when sound play should stay on the stub |
| `browse.stub` | test or host check | Present when browse should write a stub frame instead of launching the device browser |
| `camera.stub` | test or host check | Present when the body should use the stub camera |
| `devices.stub` | test or host check | Stub device lines used instead of live USB, disk, and network scans |
| `flipper.stub` | test or host check | Present when the body should use the Flipper stub. Guests cannot call Flipper actions |
| `discover.stub` | test or host check | Stub LAN discovery lines |

### Monitoring and desktop

| Path | Created by | Contents |
| --- | --- | --- |
| `mind/mail.outbox` | internet `mail.send` with `mail.stub` | Last stub internet letter |
| `mind/flipper-console.json` | `flipper.console` | Last Flipper remote prompt and reply |
| `mind/events.jsonl` | owner watch and patrol | Device attach, detach, network, and patrol notices |
| `mind/capacity.json` | boot | Last capacity rank and limit notice |
| `mind/reminders.json` | `remind.set` | Owner reminders |
| `mind/gaps.json` | `gap.record` | Jobs the catalog could not do |
| `mind/patrol.json` | owner patrol | Last sentinel snapshot |
| `mind/patrol.keys` | owner patrol | Active patrol notice keys |
| `mind/watch.json` | `watch.set` | Named watch guest |
| `mind/watch.jsonl` | owner watch | Notices logged for the watch guest |
| `mind/played.txt` | `audio.play` stub | Last stub-played sound path |
| `mind/devices.json` | owner watch | Last scanned device snapshot |
| `mind/view.json` | browse, camera, media, screen | Current desktop viewer state |
| `mind/cookies.txt` | browse and download | Cookie jar for page fetches and file downloads |
| `mind/chrome/` | browse render | Headless browser profile for device-side page capture |

## Guest record

```json
{
  "name": "helper",
  "pid": 12345,
  "alive": true,
  "job": "keep notes",
  "stopped": false
}
```

## LLM state

This is an example of the installed state from `llm-status`. Check `do llm.read` on development for the active provider, which can differ from this signed driver.

```json
{
  "driver": "stub",
  "model": "useless-stub",
  "model_hash": "<sha256>",
  "manifest_hash": "<sha256>"
}
```

## Backup and restore

1. Stop writes and verify that the owner, web server and guests for this device are stopped. Record the image revision, profile and active hash.
2. Preserve the whole home and the matching signed source with permissions intact. Keep keys, tokens, SQLite data, transcripts and logs private. A workspace archive alone omits the device identity.
3. Restore into unused storage with the same pinned trusted path. Keep the original backup intact. Do not run `init` over restored state.
4. Boot in isolation. Check the active hash, recovery record, expected authentication and model state. Read back one known file before serving callers.

The memory lock seals the owner database. It leaves other state, including workspace files and JSON mirrors, outside that protection.

## Reset

There is no reset command. For another experiment, create a fresh home and a new copy of the trusted inputs. Retire only the disposable pair after [stopping its processes](GUIDE.md#11-stop-and-reset).
