# Which model is answering?

[Useless OS](../README.md) · [Docs](INDEX.md) · [Build the image](DOCKER.md) · [Signed inputs](TRUSTED_SOURCE.md)

An echo proves that a prompt reached the test driver. A live investigation also needs a configured provider and a report you can read back. Check the [run 27 walkthrough](../examples/bench/README.md) for the difference.

## Manifest

| Manifest | Selected driver | Context | Max tokens | Threads |
| --- | --- | ---: | ---: | ---: |
| [Development host](../trusted/llm.json) | `stub` | 8192 | 512 | 4 |
| [Development image](../image/llm.json) | `llama.cpp` | 32768 | 512 | 4 |
| [Core image](../image/llm.core.json) | `none` | 8192 | 512 | 4 |
| [Bench image](../profiles/bench/llm.json) | `llama.cpp` | 16384 | 512 | 4 |

Local image manifests pin the Qwen3-4B-Instruct-2507 GGUF. The Core image has no engine and no weights. Set `USELESS_CORE=1` on the ISO and Pi builders to package that Core image. Local builders still require the pinned pack. The [bench stub](../profiles/bench/llm.stub.json) is for fixtures.

Local and stub manifests name a relative model file and its SHA-256. Keep that file under the trusted directory. Core uses an empty file path. Missing runtime settings default to a 2048-token context, 512 output tokens and four threads. [Driver implementation](../src/llm.rs)

After boot, `home/vault/llm.json` is the installed manifest. Its `model` field is an object with `name` and `file`. `home/llm.json` is runtime state, and that file stores `model` as a string. A local model preflight reads the vault manifest. If that file is missing or malformed, the status is `UNRUN` with an installed-manifest reason. A configured Remote provider has a separate preflight for its endpoint, model and credentials. Presence of the named weights file proves only that the file exists.

## Modes

| Mode | Signed driver | Reasoning |
| --- | --- | --- |
| Core | `none` | Direct actions work. A reasoning request returns `inference_unavailable` until Remote is configured. |
| Local | `llama.cpp` | Local pack and `llama-server`. |
| Remote | `openai` or a permitted development build after `llm.configure` | OpenAI-compatible endpoint, model name and optional key. |
| Stub | `stub` | Host test driver that echoes ordinary prompts. |

Bench stays on `llama.cpp` and forbids remote inference. On development, the [provider checks](../src/provider.rs) allow loopback test endpoints and check other hosts against the network allow list.

## Registered drivers

- **`none`** is Core. Boot does not require a model file or `llama-cli`.
- **`stub`** lets host tests exercise prompts and storage without running a live model. Use direct actions for repeatable results.
- **`llama.cpp`** uses a local model. Boot checks for `llama-cli`. The resident owner starts `llama-server` with `--jinja` and checks its health. Direct completion can use the CLI when there is no resident server. The pinned `llama.cpp` revision `e251ff1` reads both messages from private files through `--system-prompt-file` and `--file`. Prompts stay off process arguments.
- **`openai`** is the OpenAI-compatible remote driver. Development policy may use it as the signed primary driver. Bench excludes it.

## Configure Remote

**Remote sends prompts and tool results to the chosen service.** Use a test workspace and check the destination before storing a key. The restricted bench profile excludes Remote. Named clients cannot change the provider.

1. On a development device, open **Device** and choose **Remote**. Enter the provider's OpenAI-compatible base URL and model name. A loopback URL inside Docker points back to the container.
2. Enter the key in the **API key** field if required. A blank key keeps the existing credential. Click **Save**. Check the settings and key storage results separately, then select **Probe**. The probe sends a small request and can consume provider quota.
3. Check the active mode, model and reasoning status. The current console labels a Remote provider **Configured** when local checks pass. A successful probe has a separate timestamp. Start a new turn with a public test case and inspect the result. A successful probe only checks communication.

For a CLI setup, replace the example endpoint and model first. Use a disposable [development home](LEARN.md#1-what-this-os-is). The first command stores settings. Keep the key out of its JSON.

```sh
target/debug/useless --home "$DEMO/home" do llm.configure \
  --text '{"mode":"remote","endpoint":"https://api.example.com/v1","model":"example-model"}'
target/debug/useless --home "$DEMO/home" do secret.ask frontier
target/debug/useless --home "$DEMO/home" do llm.probe
target/debug/useless --home "$DEMO/home" do llm.read
```

For Core Talk, enter `llm.configure` followed by the same JSON object without shell quoting. The [configuration skill](../trusted/skills/configure-llm/SKILL.md) describes the agent path. Keep keys in the dedicated password field or terminal prompt. `secrets/frontier.key` is separate from `provider.json`. Changing provider mode leaves the stored key on disk.

Development policy may pin `llm.remote_endpoint`, `llm.remote_model`, `llm.input_classes`, `llm.timeout_s` and `llm.cost_budget`. A mismatch, a disallowed input class, or an exhausted budget fails closed.

A public endpoint without a stored key fails closed unless the operator marks the provider keyless. Loopback test endpoints may omit a key.

For a remote turn, the [model harness](../src/harness.rs) sends one native tool per allowed action up to 128 tools. Above that count it exposes a single `body` tool. The dispatcher accepts an allowed action name and optional target and text. The runtime checks each call against policy. Bench uses local inference.

For Remote, the harness sets the requested output limit to the larger of `runtime.max_tokens` and 1,024. A signed setting of 512 therefore requests **up to 1,024 tokens**. The model can finish sooner, and a long response can still be cut off. Local inference uses the signed limit. A model turn can use up to 16 tool rounds. Check the retrieved file before scoring a report.

## Readiness

Run `llm-status` for the installed driver, model name and hashes. Check `do llm.read` where permitted or the operator’s `GET /api/llm` for the active provider. A host with a signed stub manifest can still run a Remote conversation. To inspect the running service use the operator's `GET /api/status` field `model_state` or read `mind/model.state`. The first line is the state. A second line can explain it.

| State | What to do |
| --- | --- |
| `Starting` | Wait for loading and health checks. |
| `Ready` | Run a small real task and retrieve its output. Record the driver and device alongside it. A configured Remote provider also reports Ready. |
| `Degraded` | Check the reason, binaries and owner log before retrying. A failed probe can leave this state. |
| `Unavailable` | Core has no provider. Direct actions continue. Configure Remote if policy allows it. |
| `Stub` | Use the host checks. Record inference as untested. |

The [model supervisor](../src/model.rs) tracks the resident child. A responsive web server or the presence of `owner.port` alone does not establish readiness.

## Update path

1. Stop active turns. Back up the [home and pinned directory](STATE.md#backup-and-restore).
2. Put the new model in the pinned directory. Review `llm.json`, including its relative file name and expected digest.
3. Run `sign` for that home. Use `llm-update` when only model inputs changed. Use `boot` when the prompt, skills or policy also changed.
4. Compare installed hashes and restart the owner to load the chosen model. Check readiness and retrieve a new report before attributing a result to it.

The model-only update stages the signed pack, checks the driver, runs `self.read`, then activates. A failed health probe or disposable task restores the previous vault. Remote endpoint and model changes use `llm.configure` and do not rewrite the signed pack. An active turn keeps the provider revision it started with. A later save applies to the next turn.
