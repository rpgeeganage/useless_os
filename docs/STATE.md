# State

All mutable device state lives under `--home`, default `var/` on the host and `/var/lib/useless` in the Docker image.

Keep bench and development homes separate. A profile switch must never overwrite an existing home or silently re-sign it. First start signs only when `config.json` is absent.

## Files

| Path | Created by | Contents |
|---|---|---|
| `config.json` | `init` | Pinned trusted directory and owner public key |
| `owner.key` | `init` | Hex Ed25519 private key, mode `0600` on Unix |
| `vault/prompt.md` | `boot` | Verified prompt bytes |
| `vault/policy.json` | `boot` | Verified policy bytes |
| `vault/llm.json` | `boot` / `llm-update` | Verified LLM manifest |
| `vault/skills/<name>/SKILL.md` | `boot` | Verified Agent Skills pack |
| `vault/<model file>` | `boot` / `llm-update` | Verified model bytes |
| `vault/bundle.hash` | `boot` / `llm-update` | Combined bundle hash |
| `llm.json` | `boot` / `llm-update` / `llm.read` | Last loaded driver state |
| `workspace/` | `init` / `boot` | Mind files. This is home |
| `workspace/agents/<name>/` | `guest.build` | Guest workspace |
| `agents/<name>/` | `guest.build` | Guest prompt, policy, cwd, and history |
| `mind/history.jsonl` | owner turn | Owning-agent history, one `user:` or `agent:` line per record |
| `mind/a2a/` | A2A send, get, list, cancel | One JSON task file per A2A task id, including the creating caller |
| `mind/acp/` | ACP `session/new` | One JSON file per ACP session id, including the creating caller |
| `mind/busy` | owner turn | Present while the owner is answering |
| `mind/secret.pending` | `secret.ask` during a turn | Secret target waiting for the console or web form |
| `mind/secret.reply` | console, web `/api/secret`, or `intend` | One captured secret, mode `0600`. Deleted after the body stores it |
| `mind/llama.url` | owner | Resident llama-server URL |
| `mind/llama.pid` | owner | Resident llama-server pid |
| `mind/model.ready` | owner | Present when the owner finished model load |
| `secrets/smtp.json` | `mail.setup` | SMTP host, user, and from address |
| `secrets/smtp.pass` | `secret.ask smtp` | SMTP password |
| `secrets/peer.tokens` | `peer.login` | Peer caller tokens |
| `mail.stub` | test or host check | Keeps internet mail on the device and writes `mind/mail.outbox` |
| `mind/mail.outbox` | internet `mail.send` with `mail.stub` | Last stub internet letter |
| `mind/flipper-console.json` | `flipper.console` | Last Flipper remote prompt and reply |
| `mind/events.jsonl` | owner watch and patrol | Device attach, detach, network, and patrol notices |
| `mind/world.json` | `world.write` | Durable owner world facts, mirrored from SQLite |
| `mind/agent.db` | memory, calendar, mail, peers | Owner SQLite database. Removed while the vault is locked |
| `mind/agent.db.sealed` | `crypt.enable` | Sealed owner database |
| `mind/capacity.json` | boot | Last capacity rank and limit notice |
| `capacity.stub` | test or host check | Forces RAM, CPU, or disk numbers for capacity ranking |
| `wifi.stub` | test or host check | Stub Wi-Fi network names |
| `speech.stub` | test or host check | Stub speech text |
| `peer.stub` | test or host check | Makes peer ping succeed without a live device |
| `crypt.on` | `crypt.enable` | Present when vault encryption is on |
| `secrets/crypt.salt` | `crypt.enable` | Vault encryption salt |
| `secrets/crypt.check` | `crypt.enable` | Sealed check bytes used by `crypt.unlock` |
| `mind/reminders.json` | `remind.set` | Owner reminders |
| `mind/gaps.json` | `gap.record` | Jobs the catalog could not do |
| `mind/patrol.json` | owner patrol | Last sentinel snapshot |
| `mind/patrol.keys` | owner patrol | Active patrol notice keys |
| `mind/watch.json` | `watch.set` | Named watch guest |
| `mind/watch.jsonl` | owner watch | Notices logged for the watch guest |
| `mind/played.txt` | `audio.play` stub | Last stub-played sound path |
| `agents/<name>/world.json` | guest `world.write` | Guest world facts |
| `agents/<name>/agent.db` | guest memory | Guest SQLite database |
| `agents/<name>/reminders.json` | guest `remind.set` | Guest reminders |
| `workspace/backups/` | `world.backup` | Workspace backup archives |
| `media.stub` | test or host check | Stub removable disk directory |
| `clip.stub` | test or host check | Stub clipboard file |
| `audio.stub` | test or host check | Present when sound play should stay on the stub |
| `mind/devices.json` | owner watch | Last scanned device snapshot |
| `mind/view.json` | browse, camera, media, screen | Current desktop viewer state |
| `mind/cookies.txt` | browse and download | Cookie jar for page fetches and file downloads |
| `mind/chrome/` | browse render | Headless browser profile for device-side page capture |
| `workspace/camera/` | `cam.snap` | Camera pictures. Live preview uses `camera/live.jpg` |
| `workspace/screen/` | `screen.snap` | Screenshots |
| `workspace/browse/` | `browse.open` | Saved page notes. Live view uses `browse/live.png` |
| `browse.stub` | test or host check | Present when browse should write a stub frame instead of launching the device browser |
| `camera.stub` | test or host check | Present when the body should use the stub camera |
| `devices.stub` | test or host check | Stub device lines used instead of live USB, disk, and network scans |
| `flipper.stub` | test or host check | Present when the body should use the Flipper stub. Guests cannot call Flipper actions |
| `owner.pid` | `owner` | Resident owner pid |
| `owner.port` | `owner` | Resident owner localhost port |
| `vault.prev/` | `boot` | Copy of the previous vault |
| `cwd` | `init` / `dir.chdir` | Session directory relative to the workspace |
| `secrets/frontier.key` | `secret.ask` | Frontier API key, mode `0600` |
| `secrets/wifi.key` | `secret.ask` wifi | Wi-Fi passphrase, mode `0600` |
| `secrets/vault.key` | `secret.ask` vault | Vault passphrase, mode `0600` |
| `secrets/auth.pass` | `secret.ask` auth | Caller passphrase, mode `0600`. Absent on first boot |
| `secrets/auth.hash` | `auth.enable` | Caller passphrase hash. Absent until authentication is turned on |
| `secrets/web.token` | web login | Operator web token |
| `secrets/callers.json` | `caller.add` or login with `caller` | Per-caller tokens |
| `mind/callers/<name>/history.jsonl` | A2A or ACP turn with a caller token | That caller's transcript |
| `discover.stub` | test or host check | Stub LAN discovery lines |
| `model.lock` | driver call | Present while one mind turn is running |
| `guests.json` | guest actions | Guest name, pid, alive flag, and job |
| `self.json` | `self.read` | Last self-model |
| `booted` | `boot` | Presence means actions may run |
| `audit.jsonl` | gated actions | One JSON object per line |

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

```json
{
  "driver": "stub",
  "model": "useless-stub",
  "model_hash": "<sha256>",
  "manifest_hash": "<sha256>"
}
```

## Reset

This cut has no `reset` command. To start over, stop leftover guest agents if needed, delete the disposable home directory, and run `init` again.

Deleting the home does not delete `bundle.sig`. A new `init` writes a new owner key and a new signature. Restore a backup onto a fresh unused home and the last known good image. Never reset credentials silently. See [Docker](DOCKER.md).
