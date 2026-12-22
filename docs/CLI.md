# CLI

The binary is `useless`. From the repository root:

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

Verifies the trusted bundle and model, installs the vault, and loads the driver.

Success output:

```text
booted <bundle_hash>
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

Requires boot. Opens the agent terminal. Each line is the user prompt. `quit` and `exit` close the console. The console attaches to the resident owner.

### `owner`

Requires boot. Starts the resident owning agent on localhost. Writes `owner.pid` and `owner.port`. Console, web, and `intend` start this process if it is not already running.

### `web`

```sh
useless web [--listen 127.0.0.1:8787]
```

Requires boot. Serves the owning-agent web console. The default listen address is `127.0.0.1:8787`, or `USELESS_WEB_LISTEN` when that variable is set. Each submitted line is a user prompt sent to the resident owner. The page is not a shell.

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
| `file.stat` | relative workspace path | no |
| `file.pack` | folder path | archive name |
| `file.unpack` | archive path | optional destination folder |
| `dir.pwd` | no | no |
| `dir.list` | optional path | no |
| `dir.chdir` | path, `home`, or `~` | no |
| `dir.make` | path | no |
| `dir.delete` | path | no |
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
| `secret.ask` | `frontier` | no |
| `secret.status` | no | no |
| `guest.spawn` / `guest.build` | guest name | job text |
| `guest.tell` | guest name | message |
| `guest.list` | no | no |
| `guest.kill` | guest name | no |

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
| `file.pack` | `packed <folder> to <archive>` |
| `file.unpack` | `unpacked <archive> to <folder>` |
| `pkg.search` | Pretty-printed package preview JSON |
| `pkg.install` | Pretty-printed package preview JSON after install |
| `secret.ask` | `frontier key stored` |
| `secret.status` | Whether a frontier key is stored |
| `guest.spawn` / `guest.build` | `built <name> pid <pid>` |
| `guest.tell` | Guest reply text |
| `guest.list` | Pretty-printed guest JSON |
| `guest.kill` | `killed <name>` |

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
