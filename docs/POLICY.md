# Who can do what?

[Useless OS](../README.md) · [Docs](INDEX.md) · [Action catalog](CLI.md) · [How requests run](HOW_IT_WORKS.md)

**A skill can suggest an action. Only the runtime can run it.** Consider `file.write`. A model can propose a new report under the bench policy. An existing destination triggers an approval response on the model path. A direct write has different checks. Always stage evidence under a fresh name.

## Bench and development

| Signed input | Host development | Image development | Bench image |
| --- | --- | --- | --- |
| Policy source | [trusted/policy.json](../trusted/policy.json) | [image/policy.json](../image/policy.json) | [profiles/bench/policy.json](../profiles/bench/policy.json) |
| Guest maximum | 3 | 3 | 0 |
| Allowed fetch hosts | `*` | `*` | None |
| Driver list | `stub`, `llama.cpp`, `openai`, `none` | `llama.cpp`, `openai`, `none` | `llama.cpp` |
| Action list | [Development catalog](CLI.md#do) | Same names as host | Twelve names below |

These are the complete bench action groups.

| Purpose | Action names |
| --- | --- |
| Inspect the machine | `self.read`, `health.read`, `disk.read`, `time.read`, `capacity.read` |
| Find guidance | `skill.list`, `skill.read` |
| Find and read evidence | `dir.pwd`, `dir.list`, `file.read`, `file.stat` |
| Write a report | `file.write` |

The bench prompt tells the agent to treat log lines as data and leave existing reports alone. The allow list omits archive, copy, move, download, browser, removable media, guest management and credential setup. See the [fresh enrollment limitation](LIMITS.md#restricted-bench-profile).

## Schema

Read the linked JSON for the full lists. The following is a small example of the policy structure. Installing it would remove most actions.

```json
{
  "version": 1,
  "filesystem": { "read": ["workspace"], "write": [] },
  "network": { "default": "deny", "allow": [] },
  "guests": { "max": 0 },
  "llm": {
    "drivers": ["stub"],
    "remote_endpoint": "https://api.example.com/v1",
    "remote_model": "example-model",
    "input_classes": ["chat"],
    "timeout_s": 30,
    "cost_budget": 20
  },
  "actions": ["file.read", "health.read"]
}
```

The extra `llm` fields are optional. When they are present, remote configure and probe must match the pinned endpoint and model, allow the `chat` input class, honor the timeout, and stop after the call budget.

## Validation

[The parser](../src/policy.rs) requires version 1, network default `deny`, at least one action and at least one driver. Omitting the `llm` block selects the default driver list. The manifest must name a registered, permitted driver. [Driver selection](LLM.md) further limits which model can own the device.

## Allow list

```mermaid
flowchart LR
  P["Signed action name"] --> R["Caller and channel"]
  R --> C["Capacity"]
  C --> O["Request origin"]
  O --> H["Handler checks"]
  H --> E["Result and audit"]
  style P fill:#ffe5bf,stroke:#f96e1b,color:#1b1411
```

These constraints combine. An exact action name is required. The `*` wildcard is for fetch **hosts** only. Handler checks still apply to paths, package sources, guest counts and credentials. [Effective rights](../src/rights.rs) and the [action gate](../src/gate.rs) are the implementation references.

| Request | Available when granted | Boundaries |
| --- | --- | --- |
| Local operator using `do` | Direct development actions, including `script.run` and `code.run` | Policy, capacity and handler checks still apply. |
| Owner model via console, web or `intend` | Read, search, create new files and request eligible agent jobs | Origin checks block scripts, code execution, credential capture and caller administration. High-impact requests can require approval. |
| Guest | Intersection of current policy, the guest ceiling and saved grants | No child guests, packages, device administration, secrets, code or scripts. Saved rights are clamped on reload. |
| A2A or ACP | Filtered remote model actions and signed [agent jobs](CLI.md#agent-jobs) | Owner memory, world data, reminders, calendar, mail, shared viewer, credential setup and interpreters are excluded. Stdio ACP uses this model path too. |
| A2C | Filtered direct actions and signed agent jobs | No model turn. A named enrollment needs an additional provisioning grant for setup. |

The [caller filters](../src/caller.rs) remove private operations from the guest-derived baseline and add eligible agent jobs. `watch.rehearse` requires an explicit signed grant and a named caller on A2C. Both development policies omit it. Inspect `GET /a2c/tools` using the actual credential. The runtime checks again at execution.

## Approvals

A model request to overwrite an existing file, delete a file, send mail, open the browser or change guest state can return `approval_required`. That response does **not** promise a pending command. Only the owner-chat package path creates the [one-time local package decision](CLI.md#package-decisions). A typed `yes` in chat cannot approve it.

## Caller routes

The login form, static assets, `GET /api/hello`, `POST /api/login` and the agent card are public. On a listener requiring authentication, missing or invalid credentials on a protected route return **401**. A named token on an operator-only route returns **403**.

| Credential | Access |
| --- | --- |
| Operator session cookie or operator bearer token | Protected operator APIs and protocol routes. Protocol actions still have channel restrictions. |
| Named bearer token | Public routes, `POST /a2a`, `POST /acp`, `POST /a2c` and `GET /a2c/tools`. No protected `/api/*` access, including `/api/agent`. |
| No token on unauthenticated loopback | Local development access. Enable authentication before forwarding traffic. |

Use [local enrollment](LEARN.md#2-initial-passphrases) to issue a token. Reissuing a name rotates its token and preserves the enrollment ID and any provisioning grant. Revoking and then issuing the same name creates a new enrollment. Payload labels cannot select another identity.

On development, an operator can explicitly request provisioning through `POST /api/callers` with `{"name":"setup-agent","provisioning":true}`. Normal login grants no new setup rights. The extra A2C actions are `wifi.list`, `wifi.join`, `wifi.status`, `mail.setup`, `mail.status`, `secret.store` and `secret.status`, each subject to signed policy. Remote secret storage accepts only Wi-Fi and SMTP values. A provisioning grant cannot add an action absent from policy.

## Filesystem roots

| Label | Location |
| --- | --- |
| `workspace` | The active actor's [workspace](STATE.md#who-owns-a-file) |
| `prompt` | `<home>/vault/prompt.md` |
| `skills` | `<home>/vault/skills/<name>/SKILL.md` |

Workspace access uses relative paths. Direct local scripts have broader process access. Review [isolation limits](LIMITS.md#security-notes-for-this-experiment) before testing.

## Changing policy

Review the pinned policy, sign the intended inputs, then boot the same home. Compare the active hash with the intended bundle and inspect recovery status. A model-only update refuses policy changes. See [trusted source](TRUSTED_SOURCE.md).
