# CLI

The binary is `useless`. Operator steps are in [How to use Useless OS](GUIDE.md). From the repository root:

```sh
cargo run -- <command>
```

Global flags must appear before the command if you override defaults:

```sh
cargo run -- --home var --trusted trusted boot
```

| Flag | Default | Used by |
|---|---|---|
| `--home` | `var` | All commands, as the state directory |
| `--trusted` | `trusted` | `init` only. Later commands use the path pinned in `config.json` |

## Commands

### `init`

Creates state, owner key, signature, and config. Verifies the model hash and driver before signing.

Success output:

```text
initialized
```

Fails if the home is already initialized.

### `sign`

Re-verifies the pinned trusted directory and re-signs it with `owner.key`.

Success output:

```text
signed <bundle_hash>
```

### `boot`

Verifies the trusted bundle and model, installs the vault, measures capacity, and writes the self-model.

Success output when every feature rank stays on:

```text
booted <bundle_hash>
```

If later ranks stay off, boot also prints the capacity notice:

```text
booted <bundle_hash>
I am limiting these features, since this machine does not have enough capacity: ...
```

### `status`

Requires init and a previous boot. Before init it fails with `device is not initialized`. After init and before boot it fails with `device is not booted`. On success it prints:

```text
booted <bundle_hash>
```

### `self-model`

Requires boot. Same as `do self.read`.

### `llm-status`

Requires boot. Prints the vault driver, model name, model hash, and manifest hash.

### `llm-update`

Owner command. Requires boot. Re-verifies the trusted source and installs a new driver or model when prompt, policy, and skills are unchanged.

Success output:

```text
updated <driver> <model_hash>
```

### `console`

Requires boot. Opens the agent terminal. The console prints the Useless OS ASCII banner, the bigger-LLM notice, the capacity notice when features are limited, and any already attached device. If caller authentication is on, the console asks for the passphrase first. Device attach and detach notices appear while the console stays open. Each line is the user prompt. `quit` and `exit` close the console. The console attaches to the resident owner.

### `owner`

Requires boot. Starts the resident owning agent on localhost. Writes `owner.pid` and `owner.port`. Console, web, and `intend` start this process if it is not already running.

### `acp`

```sh
useless acp
```

Requires boot. Speaks the Agent Client Protocol as newline-delimited JSON-RPC on stdio. An editor or client can initialize a session and send prompts to the owning mind. The command does not advertise a terminal. Prompts go to the owner. The mind may still ask the body for typed actions.

### `web`

```sh
useless web [--listen 127.0.0.1:8787]
```

Requires boot. Serves the owning-agent web console. The default listen address is `127.0.0.1:8787`, or `USELESS_WEB_LISTEN` when that variable is set. Talk is the home surface: a monospace transcript and a bottom `>` prompt. Desktop, Files, Features, Agents, and Device are tabs. On a wide screen Talk stays visible. The page shows the bigger-LLM notice, the capacity notice when features are limited, and live device events in Talk. Features lists which capacity features are on. Agents shows the A2A, ACP, and A2C doors and can issue or revoke a caller token after authentication is on. Browse, Camera, and Screen open pages, the webcam, and screenshots in the Desktop tab. Each submitted line is a user prompt sent to the resident owner. The page is not a shell.

If caller authentication is required, the page asks for the passphrase, posts it to `/api/login`, and then keeps a `useless_web` session cookie. Later API calls also accept a `Bearer` token. A login body may include `caller` to receive a separate caller token. The same listener serves the A2A card at `/.well-known/agent-card.json`, JSON-RPC at `/a2a` and `/acp`, and A2C at `/a2c`. First boot has no factory passphrase. Localhost stays open until authentication is enabled. A listen address that is not localhost requires authentication immediately. The card, `/api/hello`, `/api/login`, and `/logo.svg` stay public. See [Learn Useless OS](LEARN.md) and [How Useless OS works](HOW_IT_WORKS.md).

### `guest-serve`

```sh
useless guest-serve <name>
```

Internal command. `guest.build` starts this loop. A guest waits for `guest.tell`, runs one agent turn, and writes the reply. Do not start it by hand unless you are recovering a guest.

### `intend`

```sh
useless intend "goto my home folder"
```

Requires boot. Sends one user prompt to the resident owner. The owner keeps history across `intend` calls.

### `do`

```sh
useless do <ACTION> [TARGET] [--text TEXT]
```

| Action | Target | `--text` |
|---|---|---|
| `self.read` | no | no |
| `prompt.read` | no | no |
| `llm.read` | no | no |
| `mind.ask` | no | user text |
| `mind.enhance` | no | hard task |
| `skill.list` | no | no |
| `skill.read` | skill name | no |
| `file.read` | relative workspace path | no |
| `file.write` | relative workspace path | file contents, default empty |
| `file.append` | relative workspace path | text to add |
| `file.delete` | relative workspace path | no |
| `file.copy` | source path | destination path |
| `file.move` | source path | destination path |
| `file.find` | search text | no |
| `file.download` | http or https URL | optional workspace name |
| `file.stat` | relative workspace path | no |
| `file.pack` | folder path | archive name |
| `file.unpack` | archive path | optional destination folder |
| `dir.pwd` | no | no |
| `dir.list` | optional path | no |
| `dir.chdir` | path, `home`, or `~` | no |
| `dir.make` | path | no |
| `dir.delete` | path | no |
| `dir.copy` | folder path | destination folder |
| `net.fetch` | http or https URL | no |
| `net.status` | no | no |
| `net.conn` | no | no |
| `svc.list` | no | no |
| `svc.status` | service name | no |
| `user.list` | no | no |
| `sys.log` | optional count | no |
| `time.read` | no | no |
| `health.read` | no | no |
| `disk.read` | optional folder | no |
| `proc.list` | no | no |
| `log.read` | optional count | no |
| `pkg.search` | package name | no |
| `pkg.install` | package name | no |
| `secret.ask` | `frontier`, `wifi`, `vault`, `auth`, or `smtp` | no |
| `secret.store` | `wifi` or `smtp` | secret value. Remote A2C only |
| `secret.status` | no | no |
| `guest.spawn` / `guest.build` | guest name | job text |
| `guest.tell` | guest name | message |
| `guest.list` | no | no |
| `guest.kill` | guest name | no |
| `flipper.list` | no | no |
| `flipper.status` | no | no |
| `flipper.storage` | optional `/ext` or `/int` path | no |
| `flipper.gpio` | pin name | `read`, `in`, `out`, `set 0`, or `set 1` |
| `flipper.nfc.read` | no | no |
| `flipper.nfc.write` | Flipper `.nfc` path | `emulate` or `write` |
| `flipper.ir` | `rx` or `tx` | send text when target is `tx` |
| `flipper.subghz` | `rx` or `tx` | frequency or Flipper file path |
| `flipper.hid` | no | text to type |
| `flipper.console` | `show`, `press`, or `read` | prompt or button |
| `usb.list` | no | no |
| `event.list` | no | no |
| `browse.open` | URL or site name | no |
| `cam.list` | no | no |
| `cam.snap` | optional camera name | no |
| `media.show` | workspace image path | no |
| `screen.snap` | no | no |
| `audio.list` | no | no |
| `audio.play` | workspace sound path | no |
| `clip.read` | no | no |
| `clip.write` | no | clipboard text |
| `world.read` | optional fact name | no |
| `world.write` | fact name | fact text |
| `world.find` | search text | no |
| `world.forget` | fact name | no |
| `world.backup` | no | no |
| `gap.record` | missing job | what was tried |
| `remind.set` | reminder name | time then message |
| `remind.list` | no | no |
| `remind.cancel` | reminder name | no |
| `patrol.read` | no | no |
| `media.list` | no | no |
| `media.copy_in` | `disk/path` | workspace destination |
| `media.copy_out` | workspace path | `disk/path` |
| `watch.set` | guest name, or empty to clear | no |
| `watch.read` | no | no |
| `capacity.read` | no | no |
| `memory.read` | optional memory name | no |
| `memory.write` | memory name | memory text |
| `memory.find` | search text | no |
| `memory.forget` | memory name | no |
| `script.run` | workspace script or `inline` | command or script args |
| `code.write` | `.py` or `.js` file | program text |
| `code.run` | `.py` or `.js` file | optional args |
| `calendar.add` | event name | time then title |
| `calendar.list` | no | no |
| `calendar.cancel` | event name | no |
| `mail.setup` | SMTP host, or `smtp://` / `smtps://` URL | user and from address |
| `mail.status` | no | no |
| `mail.send` | recipient | subject and body |
| `mail.list` | no | no |
| `mail.read` | mail id | no |
| `mail.delete` | mail id | no |
| `wifi.list` | no | no |
| `wifi.join` | network name | no |
| `wifi.status` | no | no |
| `speech.speak` | no | words to say |
| `speech.listen` | no | no |
| `crypt.enable` | no | no |
| `crypt.status` | no | no |
| `crypt.unlock` | no | no |
| `auth.enable` | no | no |
| `auth.status` | no | no |
| `caller.add` | caller name | no |
| `caller.list` | no | no |
| `caller.revoke` | caller name | no |
| `peer.add` | peer name | http or https address |
| `peer.list` | no | no |
| `peer.scan` | no | no |
| `peer.ping` | peer name | no |
| `peer.login` | peer name | peer passphrase. Stores a named caller token |
| `peer.tell` | peer name | prompt |
| `peer.status` | peer name | no |

Guests keep a reduced allow list. They may use files, world facts, SQLite memory, reminders, calendar, mail send and read, `script.run`, and jailed `code.write` and `code.run`. They are denied every `flipper.*` action, `usb.list`, `event.list`, `cam.list`, `cam.snap`, `screen.snap`, `audio.list`, `audio.play`, `clip.read`, `clip.write`, `world.backup`, `gap.record`, `patrol.read`, `media.list`, `media.copy_in`, `media.copy_out`, `watch.set`, `watch.read`, `mail.setup`, packages, secrets, Wi-Fi, speech, vault encryption, caller authentication, peer devices, and guest management.

## Action output

| Action | Success stdout |
|---|---|
| `self.read` | Pretty-printed self-model JSON |
| `prompt.read` | Vault prompt text |
| `llm.read` | Pretty-printed LLM state JSON |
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
| `flipper.list` | Pretty-printed Flipper device JSON |
| `flipper.status` | Pretty-printed Flipper status JSON |
| `flipper.storage` | Pretty-printed Flipper storage JSON |
| `flipper.gpio` | Pretty-printed GPIO JSON |
| `flipper.nfc.read` | Pretty-printed NFC scan JSON |
| `flipper.nfc.write` | Pretty-printed NFC write JSON |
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

## Help

```sh
cargo run -- --help
cargo run -- help
cargo run -- do --help
```

`-h` and `--help` print help and exit 0.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | Command succeeded, or help was printed |
| 1 | Runtime command failed. The error is printed to stderr |
| 2 | CLI parse error, for example a flag placed after the subcommand |
