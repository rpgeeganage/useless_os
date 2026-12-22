# Policy

The policy is `policy.json` in the trusted directory. Boot copies the verified bytes to the vault.

## Schema

```json
{
  "version": 1,
  "filesystem": {
    "read": ["workspace", "prompt", "skills"],
    "write": ["workspace"]
  },
  "network": {
    "default": "deny",
    "allow": ["*"]
  },
  "guests": {
    "max": 3
  },
  "llm": {
    "drivers": ["stub", "llama.cpp", "openai"]
  },
  "actions": [
    "self.read",
    "prompt.read",
    "llm.read",
    "mind.ask",
    "mind.enhance",
    "file.read",
    "file.write",
    "file.append",
    "file.delete",
    "file.copy",
    "file.move",
    "file.find",
    "dir.pwd",
    "dir.list",
    "dir.chdir",
    "dir.make",
    "dir.delete",
    "skill.list",
    "skill.read",
    "net.fetch",
    "secret.ask",
    "secret.status",
    "guest.spawn",
    "guest.build",
    "guest.tell",
    "guest.list",
    "guest.kill"
  ]
}
```

If `llm` is omitted, this cut defaults the driver allow list to `stub`, `llama.cpp`, and `openai`.

## Validation

The body rejects a policy when:

- JSON is invalid
- `version` is not `1`
- `network.default` is not `deny`
- `actions` is empty
- `llm.drivers` is empty

`network.allow` is the host allow list for `net.fetch`. `*` allows any host. An empty list denies every fetch.

## Allow list

An action runs only if its exact name is in `actions`. There is no prefix match and no wildcard.

Even if an action is listed, the handler still applies its own checks:

- `prompt.read` also requires `filesystem.read` to contain `prompt`
- `file.read` also requires `filesystem.read` to contain `workspace`
- `file.write` also requires `filesystem.write` to contain `workspace`
- `skill.list` and `skill.read` also require `filesystem.read` to contain `skills`
- `guest.spawn` and `guest.build` also enforce `guests.max`
- `mind.ask` also requires the vault driver to be in `llm.drivers`

The signed `llm.json` driver must also be in `llm.drivers` at `init`, `sign`, `boot`, and `llm-update`.

## Filesystem roots

Root names are labels, not host paths.

| Label | Actual directory or file |
|---|---|
| `workspace` | `<home>/workspace/` |
| `prompt` | `<home>/vault/prompt.md` |
| `skills` | `<home>/vault/skills/<name>/SKILL.md` |

The mind never receives a host path for the vault, owner key, or model through a successful `file.read`. Workspace paths that are symlinks or extra hard links are rejected.

## Changing policy

1. Edit the trusted `policy.json`.
2. Run `useless sign`.
3. Run `useless boot`.

`llm-update` refuses a policy change and requires `boot`. Until `boot` succeeds, actions keep using the previous vault policy.
