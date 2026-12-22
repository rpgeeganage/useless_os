# How Useless OS works

This document describes the current Useless OS cut in full. If a behavior is not listed here, this cut does not implement it.

## 1. What Useless OS is

Useless OS is a CLI appliance. The device exists to run one owning agent.

| Role | In this cut | Privilege |
|---|---|---|
| Body | The `useless` binary and the files under the home directory | Holds the owner key, vault, policy gate, LLM driver, guests, and audit log |
| Mind | A caller of `useless do`, `useless console`, or later a model loop | Can request typed actions only |
| Model | A verified weights file loaded by a driver | Answers `mind.ask`. It cannot change policy or drivers |

There is no graphical interface. The shipped test image is Debian 13 ARM64 in Docker, with `llama.cpp` and a Qwen3 4B GGUF.

Guest agents in this cut are host processes named by the mind and owned by the body.

## 2. Design rules this cut enforces

1. Prompt, policy, LLM manifest, and model enter only from the pinned trusted directory.
2. The trusted bundle must carry a valid Ed25519 signature from the owner key.
3. Boot fails closed if the signature, policy, driver, or model hash is missing or wrong.
4. After boot, mind actions run against the installed vault, not against live edits in the trusted directory.
5. The mind cannot write the vault, the policy, the prompt, the owner key, the driver, or the model through the action API.
6. Filesystem actions stay inside the workspace.
7. Network actions are absent from the default policy and are denied.
8. The body can spawn a guest up to the policy maximum and can kill a named guest.
9. The mind can ask the loaded driver. Only the owner can update the LLM, and only from the trusted directory after a new signature.
10. Every gated action writes an audit line.

## 3. Repository layout

| Path | Role |
|---|---|
| `trusted/prompt.md` | Mind prompt in the host trusted source |
| `trusted/policy.json` | Deterministic policy in the host trusted source |
| `trusted/llm.json` | Signed driver and model manifest |
| `trusted/models/stub.weights` | Tiny host-test weights |
| `trusted/bundle.sig` | Hex Ed25519 signature written by `init` or `sign` |
| `src/` | Rust body |
| `image/` | Docker appliance files and the cached GGUF |
| `var/` | Host device state created by `init` and `boot` |
| `docs/` | This documentation |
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
6. Loads prompt, policy, `llm.json`, and the model file. It checks the model SHA-256 and that policy allows the named driver.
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
3. Reads and verifies prompt, policy, `llm.json`, model hash, and signature.
4. Checks that the named driver is registered. If the driver is `llama.cpp`, the body also requires the `llama-cli` binary.
5. Writes the verified prompt, policy, and `llm.json` into the vault.
6. Copies the verified model bytes into the vault and checks the copied hash.
7. Writes `bundle.hash`, `llm.json` state, and `booted`.

If verification fails, boot returns an error. A previous vault may still be present from an earlier boot. This cut does not implement A/B slots.

Actions refuse to run until `booted` exists.

### 4.4 `llm-update`

`useless llm-update` is an owner command. It is not a mind action.

1. Requires init and a previous boot.
2. Loads the current vault bundle.
3. Re-verifies the trusted directory signature, policy, driver, and model hash.
4. Refuses if the trusted prompt hash or policy hash differs from the vault. Those changes require `boot`.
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
5. Dispatches the action.
6. Appends an audit record.
7. Prints the result or exits non-zero.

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
bundle_hash  = SHA-256(prompt.md bytes || 0x00 || policy.json bytes || 0x00 || llm.json bytes)
signature    = Ed25519_sign(owner_private_key, bundle_hash ASCII hex)
```

`llm.json` contains the expected `model.sha256`. Boot and update fail if the model file does not match that value.

The signature file contains the hex encoding of the 64-byte signature.

## 6. Policy gate

Default host policy allows the `stub` and `llama.cpp` drivers. The Docker image policy allows only `llama.cpp`.

Allowed default actions:

| Action | Target | Text | Effect |
|---|---|---|---|
| `self.read` | unused | unused | Returns and writes the self-model |
| `prompt.read` | unused | unused | Returns vault prompt text if policy allows reading `prompt` |
| `llm.read` | unused | unused | Returns driver, model name, and hashes |
| `mind.ask` | unused | user text | Sends the vault prompt and user text to the loaded driver |
| `file.read` | relative path | unused | Reads a workspace file |
| `file.write` | relative path | file contents | Writes a workspace file and prints `wrote <relative-path>` |
| `guest.spawn` | guest name | unused | Starts a `sleep 3600` process |
| `guest.list` | unused | unused | Returns guest records |
| `guest.kill` | guest name | unused | Sends `SIGTERM` to that guest pid |

Any other action name is denied, including `network.connect`.

### Path rules

`file.read` and `file.write` accept only a relative path inside the workspace. Absolute paths, `..`, root components, any symlink on the walked path, and any file with more than one hard link are rejected.

The model path in `llm.json` uses the same confinement against the trusted directory and the vault.

### LLM rules

`mind.ask` requires non-empty `--text` after trimming whitespace. The body loads the vault driver and vault model. The driver name must still be allowed by vault policy.

The host default driver is `stub`. The Docker image driver is `llama.cpp`, which runs `llama-cli` with the vault prompt as the system prompt. The driver strips the `llama-cli` banner and returns the model reply text.

### Guest rules

A guest name is required. The name cannot be empty and cannot contain `/` or `..`.

The spawned process is `sleep` from `PATH`, with argument `3600`. It is not a second Useless OS mind.

## 7. Drivers

Drivers are compiled into the body.

| Driver | Purpose |
|---|---|
| `stub` | Deterministic host and test driver. Reads the stub weights as text |
| `llama.cpp` | Runs `llama-cli` against the vault GGUF |

`llama-cli` is found from `USELESS_LLAMA_BIN`, then `/usr/lib/useless/bin/llama-cli`, then `/usr/local/bin/llama-cli`, then `PATH`. If `USELESS_LLAMA_BIN` is set and missing, lookup fails closed.

An unknown driver name fails closed at manifest parse.

To replace the model or switch drivers, put the new files in the trusted directory, update `llm.json`, run `sign`, then run `llm-update` if prompt and policy are unchanged.

## 8. Self-model

`self.read` builds a JSON object with device name, boot flag, prompt hash, policy hash, bundle hash, LLM driver, model name, model hash, rights, guests, and health.

## 9. Audit log

Each gated action appends one JSON line to `audit.jsonl`. Boot, init, sign, status, llm-status, and llm-update do not write audit lines.

## 10. Failure behavior

| Condition | Result |
|---|---|
| `init` on an already initialized home | Error: device is already initialized |
| `sign`, `boot`, `llm-update`, action, or `status` before init | Error: device is not initialized |
| Action, `status`, `llm-status`, or `llm-update` after init and before boot | Error: device is not booted |
| Missing `prompt.md`, `policy.json`, `llm.json`, or model file | Error: trusted source is missing that file |
| Model bytes do not match `llm.json` | Error: llm model hash does not match the signed manifest |
| Driver not in policy | Error: llm driver ... is not allowed by policy |
| Unknown driver | Error: llm driver ... is not registered |
| Edited trusted files without `sign` | Error: bundle signature is invalid |
| `llm-update` after a prompt or policy change | Error: prompt or policy changed; boot is required |
| `llama.cpp` selected and `llama-cli` missing | Error: llama.cpp driver binary is not installed |
| Action not in policy | Error: action ... is not allowed |
| Path escape | Error: path escapes the workspace |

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
| `src/console.rs` | CLI console |
| `src/state.rs` | home paths and JSON state |
| `src/selfmodel.rs` | self-model shape |
| `src/lib.rs` | crate exports |

## 12. Tests

`cargo test` runs `tests/runtime.rs` with the stub driver. The tests cover signature failure, workspace confinement, symlink and hard-link escape, network deny, guest kill, bad model hash, model symlink escape, `mind.ask`, signed LLM update, update refusal after a prompt change, and policy denial of a driver.

## 13. Docker appliance

See [Docker](DOCKER.md). The image ships Debian, `useless`, `llama-cli`, the signed-at-first-boot trusted files, and the Qwen GGUF.
