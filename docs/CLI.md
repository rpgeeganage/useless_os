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

Owner command. Requires boot. Re-verifies the trusted source and installs a new driver or model when prompt and policy are unchanged.

Success output:

```text
updated <driver> <model_hash>
```

### `console`

Requires boot. Opens a CLI prompt. Commands: `help`, `status`, `self`, `prompt`, `llm`, `ask`, `read`, `write`, `spawn`, `guests`, `kill`, `quit`.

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
| `file.read` | relative workspace path | no |
| `file.write` | relative workspace path | file contents, default empty |
| `guest.spawn` | guest name | no |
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
| `guest.spawn` | `spawned <name> pid <pid>` |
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
