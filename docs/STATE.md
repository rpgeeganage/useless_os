# State

All mutable device state lives under `--home`, default `var/` on the host and `/var/lib/useless` in the Docker image.

## Files

| Path | Created by | Contents |
|---|---|---|
| `config.json` | `init` | Pinned trusted directory and owner public key |
| `owner.key` | `init` | Hex Ed25519 private key, mode `0600` on Unix |
| `vault/prompt.md` | `boot` | Verified prompt bytes |
| `vault/policy.json` | `boot` | Verified policy bytes |
| `vault/llm.json` | `boot` / `llm-update` | Verified LLM manifest |
| `vault/<model file>` | `boot` / `llm-update` | Verified model bytes |
| `vault/bundle.hash` | `boot` / `llm-update` | Combined bundle hash |
| `llm.json` | `boot` / `llm-update` / `llm.read` | Last loaded driver state |
| `workspace/` | `init` / `boot` | Mind files |
| `guests.json` | guest actions | Guest name, pid, alive flag |
| `self.json` | `self.read` | Last self-model |
| `booted` | `boot` | Presence means actions may run |
| `audit.jsonl` | gated actions | One JSON object per line |

## Guest record

```json
{
  "name": "helper",
  "pid": 12345,
  "alive": true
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

This cut has no `reset` command. To start over, stop leftover `sleep` guests if needed, delete the home directory, and run `init` again.

Deleting the home does not delete `bundle.sig`. A new `init` writes a new owner key and a new signature.
