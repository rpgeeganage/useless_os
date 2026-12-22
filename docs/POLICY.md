# Policy

The policy is `policy.json` in the trusted directory. Boot copies the verified bytes to the vault.

## Schema

```json
{
  "version": 1,
  "filesystem": {
    "read": ["workspace", "prompt"],
    "write": ["workspace"]
  },
  "network": {
    "default": "deny",
    "allow": []
  },
  "guests": {
    "max": 3
  },
  "llm": {
    "drivers": ["stub", "llama.cpp"]
  },
  "actions": [
    "self.read",
    "prompt.read",
    "llm.read",
    "mind.ask",
    "file.read",
    "file.write",
    "guest.spawn",
    "guest.list",
    "guest.kill"
  ]
}
```

If `llm` is omitted, this cut defaults the driver allow list to `stub` and `llama.cpp`.

## Validation

The body rejects a policy when:

- JSON is invalid
- `version` is not `1`
- `network.default` is not `deny`
- `actions` is empty
- `llm.drivers` is empty

`network.allow` is stored and unused. No network action exists in this cut.

## Allow list

An action runs only if its exact name is in `actions`. There is no prefix match and no wildcard.

Even if an action is listed, the handler still applies its own checks:

- `prompt.read` also requires `filesystem.read` to contain `prompt`
- `file.read` also requires `filesystem.read` to contain `workspace`
- `file.write` also requires `filesystem.write` to contain `workspace`
- `guest.spawn` also enforces `guests.max`
- `mind.ask` also requires the vault driver to be in `llm.drivers`

The signed `llm.json` driver must also be in `llm.drivers` at `init`, `sign`, `boot`, and `llm-update`.

## Filesystem roots

Root names are labels, not host paths.

| Label | Actual directory or file |
|---|---|
| `workspace` | `<home>/workspace/` |
| `prompt` | `<home>/vault/prompt.md` |

The mind never receives a host path for the vault, owner key, or model through a successful `file.read`. Workspace paths that are symlinks or extra hard links are rejected.

## Changing policy

1. Edit the trusted `policy.json`.
2. Run `useless sign`.
3. Run `useless boot`.

`llm-update` refuses a policy change and requires `boot`. Until `boot` succeeds, actions keep using the previous vault policy.
