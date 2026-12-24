# Follow a request through Useless OS

[Useless OS](../README.md) · [Docs](INDEX.md) · [Architecture](architecture.md) · [Action catalog](CLI.md#do) · [State](STATE.md)

## 1. Where did the report go?

A client writes [run-27.log](../examples/bench/run-27.log) through A2C, asks the resident agent to investigate through A2A, and reads back `report-27.txt` through A2C. If the agent says “done” and the file is missing, you have three separate operations to inspect.

| Step | What crosses the interface | What to verify |
| --- | --- | --- |
| Stage | A2C `file.write` with a tool call ID | Read the log back as the same caller. Check the final two lines. |
| Investigate | A2A `SendMessage` with a message ID | Keep the task ID. Check its final state and the actions the agent attempted. |
| Collect | A2C `file.read` with a fresh tool call ID | Inspect the actual file. It should explain why the camera recovered and the disk remained full. |

The client needs a working model and an enrolled caller for this trial. The [offline version](../examples/bench/README.md) prints the plan. On a fresh bench installation, [enroll both callers locally](DOCKER.md#enroll-bench-callers).

## 2. What follows the caller?

The **enrollment** selects the caller's workspace. Switching from A2C to A2A with the same named identity preserves access to the file. A second enrollment starts with its own workspace. A caller label is a human-readable name and can be reused after revocation.

The **conversation** also depends on the channel and session. A new ACP session can have a different transcript while still seeing the same caller's files. Put evidence in a file when the next session needs it.

The **operation ID** helps the runtime recognize a retry. A2A uses `messageId`, ACP combines a session and request ID, and A2C scopes `tool_call_id` to a session. A duplicate may return a saved result. Reusing an ID with changed input can conflict. For an uncertain outcome, inspect the task and affected file before issuing a new ID. [Caller routes](POLICY.md#caller-routes) · [On-disk records](STATE.md)

### Check the report

For a file-producing [A2A request](../src/a2a.rs), say `Write report-27.txt` early in the prompt. Use a simple filename in the workspace root. The [job checker](../src/job.rs) looks for a filename after `write`, `create` or `save`. It checks the file's freshness, reads the text and applies rules for the requested result.

| A2A response field | What it tells you |
| --- | --- |
| `result.task.status.state` | Whether the turn completed. |
| `result.task.job.delivered` | Whether the checker found the expected file and accepted its timestamp. |
| `result.task.job.scores` | When available, separate delivery, required field and fact checks. |
| `result.task.job.verified` and `reason` | Whether the checks passed and where to investigate. |

A completed task can have `verified: false`. For run 27, a report that names the disk fault but says no issue recovered misses the camera restoration. On a conversational prompt with no requested file, `no declared deliverable` is expected. For an unverified declared file, another request in that context can return `-32012`. Inspect the original task and file before continuing.

## 3. Repository layout

| Directory | What lives here |
| --- | --- |
| [src](../src/) and [web](../web/) | Runtime, protocol handlers, CLI and browser console |
| [trusted](../trusted/) | Host signing inputs, including the skill pack and stub manifest |
| [image](../image/) and [profiles](../profiles/) | Appliance builds and profile-specific inputs selected before signing |
| [examples/bench](../examples/bench/) | Input logs, answer keys, a client and evaluation cases |
| [tests](../tests/) and [scripts](../scripts/) | Integration tests, offline verifiers and release tooling |

## 4. Lifecycle

1. **Initialize once.** `init` creates the device identity and records its trusted directory. Keep both locations private. The signature lives with the signing inputs.
2. **Boot.** Verify the source, stage a generation, install the vault, invalidate old approval requests and measure capacity. Boot attempts `self.read`. A recovery message deserves investigation even when the console starts.
3. **Accept work.** Console, web and protocol turns reach a resident owner over a private Unix socket. The `owner.port` marker can say `unix`. A direct `do` or A2C action can reach the gate without asking a model.
4. **Run the turn.** The model receives a bounded working set. It can request several actions, each checked separately. A2A persists a working task before the turn and saves the result before returning it.
5. **Inspect the outcome.** Compare the reply, task, audit trail and output file. A written report can still contain a bad diagnosis.

## 5. Bundle hash and signature

The device signs the lowercase ASCII hex digest of the bundle. The manifest pins the local model digest. Even a whitespace edit to a signed JSON file changes the bundle.

```text
prompt_hash  = SHA-256(prompt.md bytes)
policy_hash  = SHA-256(policy.json bytes)
llm_hash     = SHA-256(llm.json bytes)
model_hash   = SHA-256(model file bytes)
skills_blob  = for each skill in directory-name order, each file in relative-path order:
               relative path || 0x00 || file bytes || 0x00
skills_hash  = SHA-256(skills_blob)
bundle_hash  = SHA-256(prompt.md bytes || 0x00 || policy.json bytes || 0x00 || llm.json bytes || 0x00 || skills_blob)
signature    = Ed25519_sign(owner_private_key, bundle_hash ASCII hex)
```

The `none` and `openai` signed drivers have no local weights to hash. Switching provider mode leaves the signed pack intact. Each skill directory includes `SKILL.md`. Its name must match the directory. Companion files such as `check.json` also enter the signed bytes. See [the skill catalog](SKILLS.md) and [source verification](TRUSTED_SOURCE.md).

## 6. Policy gate

A skill can suggest `file.write`. The runtime still checks the origin, caller restrictions, policy, capacity and actor rights. The handler checks the path and arguments. A model request can also require approval. For example, creating a report and overwriting an existing one can have different outcomes.

A guest's effective policy is constrained by the installed owner policy. A named remote client has its own restrictions. The browser operator, a model, a guest and a named token do not have interchangeable permissions. See [the decision rules](POLICY.md) and [action arguments](CLI.md#do).

The gate reads the installed vault during use. Signing and boot verification do not protect a writable vault from a process with equivalent filesystem access. [Review the limits](LIMITS.md#security-notes-for-this-experiment) before sharing the host.

### Environment variables

Use explicit `--home` for CLI work. The image entrypoint converts its environment into CLI arguments. Keep secrets out of shell history, images and issue reports.

| Variable | Role |
|---|---|
| `USELESS_HOME` | Image and service state directory. The CLI still defaults to `--home var` |
| `USELESS_TRUSTED` | Image trusted directory used by the entrypoint at first `init` |
| `USELESS_WEB_LISTEN` | Web bind address when `--listen` is omitted. Host default is `127.0.0.1:8787`. The Docker image, ISO and Pi set `0.0.0.0:8787` |
| `USELESS_AUTH_PASSPHRASE` | Caller passphrase for `auth.enable` when nonempty. Takes precedence over `secrets/auth.pass` |
| `USELESS_VAULT_PASSPHRASE` | Vault passphrase for encryption enable, unlock, and boot unlock |
| `USELESS_FRONTIER_KEY` | Frontier key. Non-terminal `secret.ask frontier` can read it. Other targets read stdin |
| `USELESS_FRONTIER_URL` | Fallback base URL if the provider configuration has no endpoint. There is no default service. |
| `USELESS_FRONTIER_MODEL` | Fallback model name after the configured model and any signed `openai` model name. |
| `USELESS_LLAMA_BIN` | `llama-cli` path |
| `USELESS_LLAMA_SERVER` | `llama-server` path |
| `USELESS_LLAMA_URL` | Existing llama-server URL |
| `USELESS_WHISPER_MODEL` | Speech recognition model path |
| `USELESS_FLIPPER_STUB` | Force the Flipper stub when set to `1` |
| `USELESS_FLIPPER_PORT` | Flipper serial port |
| `USELESS_BROWSE_LAUNCH` | Set to `0` to keep browse on the stub renderer in tests |
| `USELESS_CHROME` | Chrome or Chromium binary used to render a page on this device |
| `USELESS_CHROME_NO_SANDBOX` | `1` disables the Chrome sandbox and weakens browser isolation |
| `USELESS_BIN` | `useless` binary path used by guests and tests |
| `USELESS_PROFILE` | Selects image inputs at build time. Changing only the runtime environment cannot replace a signed policy. |
| `USELESS_TURN_DEADLINE_MS` | Owner turn deadline in milliseconds. The default is 900000. |
| `USELESS_HTTP_CAP` | Concurrent non-lightweight web handlers. Default 32. Status, hello and selected static resources are exempt from this limit. |

## 7. Drivers

The [manifest table](LLM.md#manifest) gives the context, output cap and thread count for each profile. The host stub exercises the turn loop. Core can execute explicit actions without a model. A development operator can [configure Remote](LLM.md#configure-remote). For local inference, the owner starts or contacts a model server and checks its health. `llm-status` describes what is installed. Check `provider` and `model_state` on the operator status endpoint and run a real task to see whether inference works.

## 8. Self-model

Ask `do self.read` for the runtime's view of the device. Use `do skill.list` to find instructions and `do skill.read read-file` to inspect one. Check the installed profile and capacity when a documented action is missing. The [catalog](CLI.md#do) describes the development policy, which is wider than the bench policy.

## 9. Audit log

Look in the selected home. Separate records answer different questions.

| File | What to look for |
| --- | --- |
| `audit.jsonl` | Version 2 entries with request, actor, origin, action, decision, reason, policy hash and elapsed time. State changes can have a start entry before the outcome. |
| `mind/receipts.jsonl` | Version 1 action attempts and results. Match the actor and request ID. Some early refusals happen before a receipt starts. |
| `mind/recovery.json` | Boot recovery information. Check it when the active generation is unexpected. |

In the [disposable host demo](LEARN.md#3-start-the-device), inspect a few entries locally.

```sh
tail -n 6 "$DEMO/home/audit.jsonl"
tail -n 6 "$DEMO/home/mind/receipts.jsonl"
```

One turn can produce several entries. A start record alone cannot tell you whether an effect occurred. Keep logs private and redact identifiers before sharing excerpts.

## 10. Failure behavior

| Symptom | First check | Safe next step |
| --- | --- | --- |
| `recovered` on boot | Trusted inputs and last verified generation | Compare hashes and inspect the recovery record before serving callers. |
| Boot stops | Signature, driver, model hash and compatible generation | Restore a known matching backup. Investigate an unexpected change before signing anything. |
| HTTP 401 or 403 | Token validity and endpoint | Check the enrollment and route. A named token cannot read the operator dashboard. |
| Busy or deadline expired | Owner state, task and operation ID | Check for a saved result before retrying. An active effect may have completed. |
| Action denied | Audit reason, caller, capacity and target | Check [policy](POLICY.md). A model cannot approve its own request. |
| Report missing | Enrollment ID, task result and last write | Read the exact relative path as the original caller. Check whether an older file caused an overwrite refusal. |
| Effect unknown | Receipt, audit and target state | Reconcile the actual effect before repeating the operation. |

## 11. Source map

For a missing report, start with [identity](../src/identity.rs), [request context](../src/context.rs), [rights](../src/rights.rs), [the gate](../src/gate.rs) and [receipts](../src/receipt.rs). For a device that came back differently after a restart, start with [generations](../src/generation.rs), [the journal](../src/journal.rs), [approvals](../src/approval.rs) and [model readiness](../src/model.rs).

<details>
<summary>More runtime modules</summary>

| File | Responsibility |
|---|---|
| [`src/main.rs`](../src/main.rs) | CLI parsing and process exit |
| [`src/runtime.rs`](../src/runtime.rs) | init, sign, boot, llm-update, execute |
| [`src/bundle.rs`](../src/bundle.rs) | load, hash, sign, verify |
| [`src/llm.rs`](../src/llm.rs) | manifest, model hash, driver registry |
| [`src/policy.rs`](../src/policy.rs) | parse, validate, allow checks |
| [`src/gate.rs`](../src/gate.rs) | action dispatch, guests, audit, vault install |
| [`src/paths.rs`](../src/paths.rs) | workspace and model path confinement |
| [`src/console.rs`](../src/console.rs) | Agent console client of the owner |
| [`src/web.rs`](../src/web.rs) | Web console HTTP server, owner turn API, and A2A, ACP, and A2C doors |
| [`src/caller.rs`](../src/caller.rs) | Reduced remote-caller action list, task files, and JSON-RPC helpers |
| [`src/a2a.rs`](../src/a2a.rs) | A2A agent card and task methods |
| [`src/acp.rs`](../src/acp.rs) | ACP stdio loop and HTTP session methods |
| [`src/a2c.rs`](../src/a2c.rs) | A2C handshake and typed body actions |
| [`src/owner.rs`](../src/owner.rs) | Resident owner process and private Unix socket |
| [`src/mind.rs`](../src/mind.rs) | Durable history, working-set trim, and observation cap |
| [`src/agent.rs`](../src/agent.rs) | Agent turn. Stub keeps the JSON loop. Other drivers go through Rig |
| [`src/harness.rs`](../src/harness.rs) | Rig mind loop. Body actions are the only tools. A remote provider that caps native tools receives one body dispatcher |
| [`src/skills.rs`](../src/skills.rs) | skill pack load, catalog, and vault install |
| [`src/observe.rs`](../src/observe.rs) | time, health, disk, network, process, service, user, log, and file facts |
| [`src/flipper.rs`](../src/flipper.rs) | Flipper USB/Bluetooth discovery and typed companion actions |
| [`src/events.rs`](../src/events.rs) | USB, disk, network, and Flipper watch, plus event notices |
| [`src/desktop.rs`](../src/desktop.rs) | Browse, camera, pictures, screenshots, sound, and clipboard |
| [`src/world.rs`](../src/world.rs) | Durable world facts, gaps, backup, and the watch guest |
| [`src/store.rs`](../src/store.rs) | SQLite agent memory, and the calendar, mail, and peer tables |
| [`src/capacity.rs`](../src/capacity.rs) | Boot capacity rank, feature limits, and the user notice |
| [`src/script.rs`](../src/script.rs) | Operator `script.run` |
| [`src/code.rs`](../src/code.rs) | User-land Python 3 and JavaScript write and run |
| [`src/jail.rs`](../src/jail.rs) | User-space restrictions for code execution |
| [`src/calendar.rs`](../src/calendar.rs) | Calendar events |
| [`src/mail.rs`](../src/mail.rs) | Local device mail and internet SMTP mail |
| [`src/wifi.rs`](../src/wifi.rs) | Wi-Fi list, join, and status |
| [`src/secret.rs`](../src/secret.rs) | Surface secret capture, remote `secret.store`, and secret status |
| [`src/speech.rs`](../src/speech.rs) | Speech speak and listen |
| [`src/crypt.rs`](../src/crypt.rs) | Vault encryption, lock, and unlock |
| [`src/auth.rs`](../src/auth.rs) | Caller authentication and per-caller tokens |
| [`src/discover.rs`](../src/discover.rs) | LAN advertisement and `peer.scan` |
| [`src/peer.rs`](../src/peer.rs) | Peer list, login, status, ping, and A2A tell |
| [`src/remind.rs`](../src/remind.rs) | Reminders |
| [`src/patrol.rs`](../src/patrol.rs) | Sentinel patrol of disk, memory, model, guests, due reminders, and due calendar events |
| [`src/media.rs`](../src/media.rs) | Removable-disk list and confined copy |
| [`src/banner.rs`](../src/banner.rs) | Console ASCII art, bigger-LLM notice, and capacity notice |
| [`src/archive.rs`](../src/archive.rs) | workspace pack and unpack |
| [`src/pkg.rs`](../src/pkg.rs) | Debian package search, source preview, and install |
| [`src/guest.rs`](../src/guest.rs) | guest-serve loop |
| [`src/state.rs`](../src/state.rs) | home paths and JSON state |
| [`src/selfmodel.rs`](../src/selfmodel.rs) | self-model shape |
| [`src/lib.rs`](../src/lib.rs) | crate exports |

</details>

The [agent job dispatcher](../src/agentjob.rs) links the job actions to features such as [preview](../src/preview.rs), [resume](../src/resume.rs) and [skill checks](../src/skillcheck.rs).

## 12. Tests

Start with [host checks](TEST.md#1-host-checks), then run the [bench case](../examples/bench/README.md) on an enrolled device. Keep offline checks, live inference and physical device results separate in the [evidence record](RELEASE_READINESS.md).

## 13. Docker appliance

Use the [Docker guide](DOCKER.md) for model download, first boot and persistence. The [image guide](IMAGE.md) explains what goes into a bootable artifact.
