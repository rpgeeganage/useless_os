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

The bench prompt tells the agent to treat log lines as data and leave existing reports alone. The allow list omits archive, copy, move, download, browser, removable media, guest management and credential setup. The [local `enroll` command](DOCKER.md#enroll-bench-callers) can provision callers independently of these actions.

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

This example permits only the stub. The optional provider fields illustrate constraints, which grant no extra access. For Remote, check the allowed driver, host, actions, endpoint, model and `chat` input class. The timeout limits request time and the budget counts calls. [Provider setup](LLM.md#configure-remote)

## Validation

[The parser](../src/policy.rs) requires version 1, network default `deny` and at least one driver. It rejects an empty action list when `guests.max` is greater than zero. Omitting the `llm` block selects the default driver list. The manifest must name a registered, permitted driver. [Driver selection](LLM.md) further limits which model can own the device.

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

These constraints combine. An exact action name is required. The `*` wildcard permits network hosts. It cannot add actions. For [Remote](LLM.md#configure-remote), the provider also permits loopback test endpoints. Driver and endpoint constraints still apply. Handler checks still apply to paths, package sources, guest counts and credentials. [Effective rights](../src/rights.rs) and the [action gate](../src/gate.rs) are the implementation references.

| Request | Available when granted | Boundaries |
| --- | --- | --- |
| Local operator using `do` | Direct development actions, including `script.run` and `code.run` | Policy, capacity and handler checks still apply. |
| Owner model via console, web or `intend` | Read, search, create new files and request eligible agent jobs | Origin checks block scripts, code execution and caller administration. Keep credentials in the dedicated local prompt or password field. High-impact requests can require approval. |
| Guest | Intersection of current policy, the guest ceiling and saved grants | No child guests, packages, device administration, secrets, code or scripts. Saved rights are clamped on reload. |
| A2A or ACP | Filtered remote model actions and signed [agent jobs](CLI.md#agent-jobs) | Owner memory, world data, reminders, calendar, mail, shared viewer, credential setup and interpreters are excluded. Stdio ACP uses this model path too. |
| A2C | Filtered direct actions and signed agent jobs | No model turn. A named enrollment needs a provisioning grant for Wi-Fi and SMTP setup. It cannot configure or probe the model provider. |

The [caller filters](../src/caller.rs) remove private operations from the guest-derived baseline and add eligible agent jobs. `watch.rehearse` requires an explicit signed grant and a named caller on A2C. Both development policies omit it. Development can expose redacted provider status through `llm.read` on A2C. Inspect `GET /a2c/tools` using the actual credential. The runtime checks again at execution.

[Factory actions](SOFTWARE_FACTORY.md) and [sandbox operations](OPENSHELL.md) require explicit policy entries. A2C and direct requests can provision, build, test, install, run and remove. A resident or paired agent can ask for `factory.solve`, `factory.submit` or `sandbox.run` and check, list or cancel its own disposable jobs. These requests use the device’s [runtime permissions](OPENSHELL.md#prepare-the-device). The resident agent cannot use the individual installation or host execution steps through these tools. Model-generated Python also requires `generate_python` and a permitted provider. Direct Python requires the additional `inline_python` opt-in and executes only in the managed sandbox. Managed projects require a matching repository approval, a configured runtime and a passing test step. Removing an approval invalidates builds using that configuration. Callers can still retire their own sandbox. Native workers and externally managed workers use the separate prebuilt catalog.

[Device pipelines](FACTORY_WORKFLOWS.md) opt in to project editing and independent acceptance. `factory.discover` exposes the approved scope. Both resident and paired agents can use `factory.execute`, `factory.event` and `factory.artifacts` under policy. `factory.resume` also requires a matching opt-in pipeline, current policy and runtime, the original enrollment and a recoverable job. Recovery can re-run checks and remaining budgeted steps. Only the submitting authorized A2C scope or direct operator for its own jobs can request `factory.publish`. Incident jobs cannot publish. Keep credentials, private cases and approved endpoints outside every caller workspace. [Hardware and flags](FEATURES.md) can remove eligibility, never grant it.

The [Factory console](GUIDE.md#monitor-the-factory) requires `factory.monitor` for device-wide lifecycle metadata. Runtime probes require `sandbox.status`. Intervention also requires `factory.intervene` and `factory.cancel`. Only direct operator requests can monitor or intervene across enrollments. These two actions are excluded from A2C and model tools. Existing devices must install and boot a reviewed policy and skill bundle to opt in.

The [local deployment actions](AGENT_DEPLOYMENT.md) are outside the remote caller filters. A policy entry for `agent.deploy` alone cannot grant an A2C caller permission to start a process.

## Approvals

A model request to overwrite an existing file, delete a file, send mail, open the browser or change guest state can return `approval_required`. That response does **not** promise a pending command. Only the owner-chat package path creates the [one-time local package decision](CLI.md#package-decisions). A typed `yes` in chat cannot approve it.

## Caller routes

The login form, static assets, `GET /api/hello`, `POST /api/login` and the agent card are public. On a listener requiring authentication, missing or invalid credentials on a protected route return **401**. A named token on an operator-only route returns **403**.

| Credential | Access |
| --- | --- |
| Operator session cookie or operator bearer token | Protected operator APIs and protocol routes. Protocol actions still have channel restrictions. |
| Named bearer token | Public routes, `POST /a2a`, `POST /acp`, `POST /a2c` and `GET /a2c/tools`. No protected `/api/*` access, including `/api/agent`. |
| [Evaluator bearer token](EVAL_API.md) | Granted read-only `GET /eval/v1/*` resources and evaluation tools on `GET /a2c/tools` and `POST /a2c`. Issued locally for one enrollment. Ordinary body actions, agent turns and operator routes are unavailable. |
| No token on unauthenticated loopback | Local development access. Enable authentication before forwarding traffic. |

Use [local enrollment](LEARN.md#2-initial-passphrases) to issue a token. Reissuing a name rotates its token and preserves the enrollment ID and any provisioning grant. Revoking and then issuing the same name creates a new enrollment. Payload labels cannot select another identity.

An external agent can also [request pairing](AGENT_SETUP.md). Local approval creates a named caller without provisioning rights. The optional separate reader is limited to `eval.read.self` and `eval.export`. An approval cannot replace an existing token or change a reader's permissions. The public agent card advertises the device fingerprint and pairing version. It accepts no registration requests.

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
