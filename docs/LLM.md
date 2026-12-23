# Which model is answering?

[Useless OS](../README.md) · [Docs](INDEX.md) · [Build the image](DOCKER.md) · [Signed inputs](TRUSTED_SOURCE.md)

An echo proves that a prompt reached the test driver. A live investigation also needs a loaded model and a report you can read back. Check the [run 27 walkthrough](../examples/bench/README.md) for the difference.

## Manifest

| Manifest | Selected driver | Context | Max tokens | Threads |
| --- | --- | ---: | ---: | ---: |
| [Development host](../trusted/llm.json) | `stub` | 8192 | 512 | 4 |
| [Development image](../image/llm.json) | `llama.cpp` | 32768 | 512 | 4 |
| [Bench image](../profiles/bench/llm.json) | `llama.cpp` | 16384 | 512 | 4 |

Both image manifests pin the same Qwen3-4B-Instruct-2507 GGUF. The development image has a larger context to fit its broader tool set. ISO and Pi builders inherit the manifest from the selected image. The [bench stub](../profiles/bench/llm.stub.json) is for fixtures.

The manifest names a relative model file and its SHA-256. Keep the file under the trusted directory. Missing runtime settings default to a 2048-token context, 512 output tokens and four threads. [Driver implementation](../src/llm.rs)

## Registered drivers

- **`stub`** lets host tests exercise prompts and storage without running Qwen. Use direct actions for repeatable results.
- **`llama.cpp`** uses a local model. Boot checks for `llama-cli`. The resident owner starts `llama-server` with `--jinja` and checks its health. Direct completion can use the CLI when there is no resident server.
- **`openai`** supplies optional enhancement through an OpenAI-compatible endpoint. Boot rejects it as the signed primary driver. The development policy permits the driver. Bench excludes it.

For development, use the operator's `do secret.ask frontier` prompt for a key. A direct `do mind.enhance --text "..."` can send content outside the device when permitted. Review the endpoint and data first. See [environment variables](HOW_IT_WORKS.md#environment-variables).

## Readiness

Run `llm-status` for the installed driver, model name and hashes. To inspect the running service use the operator's `GET /api/status` field `model_state` or read `mind/model.state`. The first line is the state. A second line can explain it.

| State | What to do |
| --- | --- |
| `Starting` | Wait for loading and health checks. |
| `Ready` | Run a small real task and retrieve its output. Record the driver and device alongside it. |
| `Degraded` | Check the reason, binaries and owner log before retrying. |
| `Stub` | Use the host checks. Record inference as untested. |

The [model supervisor](../src/model.rs) tracks the resident child. A responsive web server or the presence of `owner.port` alone does not establish readiness.

## Update path

1. Stop active turns. Back up the [home and pinned directory](STATE.md#backup-and-restore).
2. Put the new model in the pinned directory. Review `llm.json`, including its relative file name and expected digest.
3. Run `sign` for that home. Use `llm-update` when only model inputs changed. Use `boot` when the prompt, skills or policy also changed.
4. Compare installed hashes and restart the owner to load the chosen model. Check readiness and retrieve a new report before attributing a result to it.

The model-only update installs the model and manifest. It does not perform the full boot generation lifecycle.
