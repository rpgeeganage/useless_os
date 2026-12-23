# LLM drivers

The mind is a model loaded by a driver. The body owns driver selection and model bytes.

```mermaid
flowchart LR
  Turn["Owner turn"] --> Local{"signed driver"}
  Local -->|stub| Stub["Host stub"]
  Local -->|llama.cpp| Llama["Resident llama-server or llama-cli"]
  Llama --> Enhance{"mind.enhance and key stored?"}
  Enhance -->|yes| Frontier["openai enhancement"]
  Enhance -->|no| Llama
```

## Manifest

`llm.json` is part of the trusted source:

```json
{
  "version": 1,
  "driver": "llama.cpp",
  "model": {
    "name": "Qwen3-4B-Instruct-2507",
    "file": "models/mind.gguf",
    "sha256": "<64 hex chars>"
  },
  "runtime": {
    "context": 32768,
    "max_tokens": 512,
    "threads": 4
  }
}
```

The Docker, ISO, and Pi manifests use context `32768` and `max_tokens` `512`, so the local mind can hold the skill catalog, the advertised body tools, and a turn. The host stub manifest can stay smaller. If `runtime` is omitted, the body defaults to context `2048`, `max_tokens` `512`, and `4` threads.

`file` must be a relative path inside the trusted directory. Symlinks, hard links, absolute paths, and `..` are rejected. `sha256` must match the file bytes.

## Registered drivers

| Name | Binary | Use |
|---|---|---|
| `stub` | none | Host development and tests |
| `llama.cpp` | `llama-server` when resident, otherwise `llama-cli` | Docker appliance and real local inference |
| `openai` | `curl` | Enhancement only. Called by `mind.enhance` after a stored key. It does not replace the local mind |

Policy `llm.drivers` is the allow list. The signed manifest must name a registered driver that policy allows.

## Update path

1. Place the new model file in the trusted directory.
2. Edit `llm.json` with the new driver, name, path, and hash.
3. Run `useless sign`.
4. Run `useless llm-update` if prompt, policy, and skills are unchanged.
5. Run `useless boot` if prompt, policy, or skills also changed.

The body copies the verified model into the vault. Later `mind.ask` calls use the vault copy.

## What the mind can do

- `llm.read` reports the loaded driver and hashes.
- `mind.ask --text "..."` asks the driver.
- The console and `intend` send the user prompt to the agent. On `llama.cpp` and `openai`, Rig runs that turn and the body actions are native tools. Host tests use the stub driver.
- The resident `llama-server` starts with `--jinja`.

The mind cannot write `llm.json`, replace weights, or choose a driver.
