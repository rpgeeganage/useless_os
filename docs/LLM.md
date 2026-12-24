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

The manifest names a relative model file and its SHA-256. Keep the file under the trusted directory. Missing runtime settings default to a 2048-token context, 512 output tokens and four threads. [Driver implementation](../src/llm.rs)

## Modes

| Mode | Signed driver | Reasoning |
| --- | --- | --- |
| Core | `none` | Direct actions work. A reasoning request returns `inference_unavailable` until Remote is configured. |
| Local | `llama.cpp` | Local pack and `llama-server`. |
| Remote | `openai`, or Core/Local after `llm.configure` | OpenAI-compatible endpoint, model name, and optional key. |
| Stub | `stub` | Host test driver. Not Core. |

Bench stays on `llama.cpp` and forbids remote inference. Selecting Remote cannot grant a host that policy denies.

## Registered drivers

- **`none`** is Core. Boot does not require a model file or `llama-cli`.
- **`stub`** lets host tests exercise prompts and storage without running a live model. Use direct actions for repeatable results.
- **`llama.cpp`** uses a local model. Boot checks for `llama-cli`. The resident owner starts `llama-server` with `--jinja` and checks its health. Direct completion can use the CLI when there is no resident server.
- **`openai`** is the OpenAI-compatible remote driver. Development policy may use it as the signed primary driver. Bench excludes it.

Configure Remote from the Device tab, from `do llm.configure`, from a Core Talk line such as `llm.configure {"mode":"remote",...}`, or through the resident agent's `configure-llm` skill. Named remote callers cannot configure the provider. Supply the endpoint and model name. Store the key with `secret.ask frontier` or the Device password field. The key stays in `secrets/frontier.key`. Status, history, and receipts never return it.

Development policy may pin `llm.remote_endpoint`, `llm.remote_model`, `llm.input_classes`, `llm.timeout_s` and `llm.cost_budget`. A mismatch, a disallowed input class, or an exhausted budget fails closed.

A public endpoint without a stored key fails closed unless the operator marks the provider keyless. Loopback test endpoints may omit a key.

A remote turn sends one native tool per allowed body action. If that list is longer than 128, the turn sends one `body` dispatcher instead. The dispatcher accepts an allowed action name, plus optional target and text. Bench stays under that limit and keeps one native tool per action. Policy still decides each call. A remote turn uses at least 1024 output tokens so a report write is not cut off by the signed 512-token pack limit. A mind turn may use up to 16 tool rounds.

## Readiness

Run `llm-status` for the installed driver, model name and hashes. To inspect the running service use the operator's `GET /api/status` field `model_state` or read `mind/model.state`. The first line is the state. A second line can explain it.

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
