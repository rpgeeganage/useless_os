# Software factory for external agents

[Home](../README.md) · [Discovery](DEBIAN_AGENT_API.md) · [Agent skill](../skills/agent-deployment/SKILL.md) · [Limits](LIMITS.md#isolation-between-agents)

**Experimental on main.** Ask the computer to take on a role or run another agent for one task. The caller supplies a goal and input. Useless OS keeps the registration, checks the device policy and handles execution. No desktop or enterprise scheduler is required.

| You have | What Useless OS does | What you need |
| --- | --- | --- |
| A `SKILL.md` file | Saves the instructions for your enrollment. Uses them as user context when you delegate a task. | A configured model for reasoning. The development stub only echoes the prompt. |
| Source to build | [Create a sandbox, build, test and install](OPENSHELL.md) a Python or Make worker. Run the task inside the same sandbox. | An approved public GitHub repository or local archive, a pinned revision and an authenticated OpenShell gateway. |
| A prebuilt worker | Finds a reviewed worker in this device’s catalog. Runs the selected native executable or invokes the configured OpenShell worker. | One matching device approval. Direct workers can run on Core without a resident model. |
| A long-running service | Supports a separate [local deployment lifecycle](AGENT_DEPLOYMENT.md) for status, restart, stop and logs. | An authorized local operator. A2C excludes `agent.deploy`. |

## Ask for another agent

Use the same paired credential for discovery and execution. Look for `agent.factory` and the individual actions in `GET /a2c/tools`. A missing action means stop. Use a separate enrollment for each caller that needs its own registrations. Send this request to `POST /a2c`.

```json
{"type":"ACTION","session_id":"build","tool_call_id":"ask-1","tool":"factory.plan","args":{}}
```

Parse the `output` string as JSON. The device replies “Show me a SKILL.md file or a repository.” It reports the target architecture, model mode and whether it found the OpenShell CLI. CLI presence alone says nothing about a running sandbox.

Use a fresh `tool_call_id` for each new operation, including a new plan after approval. Reuse an ID only to recover the same request. Check the inner `status` even if the protocol reports success. Keep secrets out of tasks, source text and output.

## Define a role

1. Send `factory.plan` with the following `args`. Serialize the complete source object once as `text`. The name must match the file’s frontmatter.
2. On `ready`, send `factory.install` with identical arguments and a new call ID. Expect `installed`. Use `factory.list` to inspect this enrollment. Existing names are never overwritten.
3. Call `factory.run` with `{"target":"reviewer","text":"Review the patch in change.txt."}`. For a role it returns `delegation_required` and a prepared message. No inference has run yet.
4. Add a fresh `messageId` and send the message to `POST /a2a`. You may also construct this message directly after installation.

```json
{"target":"reviewer","text":"{\"skill\":\"---\\nname: reviewer\\ndescription: Review changes.\\n---\\nIdentify missing tests and explain each risk.\"}"}
```

```json
{"jsonrpc":"2.0","id":1,"method":"SendMessage","params":{"message":{"messageId":"review-1","role":"ROLE_USER","metadata":{"useless":{"agent":"reviewer"}},"parts":[{"text":"Review the patch in change.txt."}]}}}
```

Supply `change.txt` in that caller’s workspace first. Inspect the task result and verify any promised file by reading it back. A role stays within the caller’s ordinary A2A rights. Its instructions can influence the model, so review the file before sending it. Roles never modify the signed skill pack. Tools invoked by the resident model can plan and list agents. Installation, worker execution and removal require explicit A2C or local requests.

## Build a repository worker

For a new build, call `sandbox.status` and use the [agent workflow](OPENSHELL.md#agent-workflow). Supply the revision, builder and optional project directory to `factory.plan`. A successful build still requires `factory.test` to pass. Try the [live smoke test](OPENSHELL.md#verify-a-live-deployment) to exercise a passing worker, a failing suite and caller boundaries.

## Run a repository worker

Send `factory.plan` with `{"target":"reviewer","text":"{\"repo\":\"https://example.org/team/reviewer\"}"}`. A `source_found` reply supplies a revision and backend. Confirm both before proceeding. For `approval_required`, request a reviewed catalog entry for that name and repository. This prebuilt path uses only the reviewed artifact. For GitHub sources use the managed build path above.

1. Plan again with the exact source, for example `{"target":"reviewer","text":"{\"repo\":\"https://example.org/team/reviewer\",\"revision\":\"reviewed-build\",\"backend\":\"native\"}"}`. Use a distinct name if a role already occupies it.
2. On `ready`, install with the same arguments. The registration pins the approval. A changed binding requires a new installation.
3. Call `factory.run` with the name and the task as plain text. The worker receives the text on standard input. Inspect `completed` or `failed` and check the output against your acceptance criteria. A successful exit alone cannot prove correctness.
4. Send `factory.remove` with `{"target":"reviewer"}` when finished. This removes only the registration. The shared approval and any external effects remain.

Use lowercase letters, digits and single interior hyphens for names, up to 64 characters. Each enrollment can register 32 agents. Source JSON and task input are each limited to 16 KiB. The device serializes factory changes. Worker tasks have a 30-second execution timeout and a 32 KiB output limit. A timeout can leave external effects or remote work in progress. Inspect before retrying.

## Prepare a device catalog

A device maintainer or provisioning system prepares the catalog once. **Every caller with factory installation and execution rights can use the approved workers.** Keep the catalog outside caller workspaces. An HTTPS URL identifies the source by exact match. The device relies on the maintainer to verify its provenance.

For a local smoke test on a disposable development device, set `USELESS_HOME` to the same state directory as the running device. These commands create a tiny stand-in worker for the example above. They stop if either file exists. Substitute your reviewed, self-contained executable and actual source details for real work.

```sh
(
  set -euC
  umask 077
  catalog="${USELESS_HOME:?set the device state directory}/factory/catalog"
  mkdir -p "$catalog"
  cd "$catalog"
  printf '%s\n' '#!/bin/sh' 'exec cat' > reviewer.worker
  digest=$(sha256sum reviewer.worker | cut -d' ' -f1)
  printf '{"repo":"https://example.org/team/reviewer","revision":"reviewed-build","backend":"native","architecture":"%s","sha256":"%s"}\n' "$(uname -m)" "$digest" > reviewer.json
)
```

Native workers must match the device architecture and fit within 128 MiB. Use a matching build for a Pi, Debian development container, VM or small server. At execution the device rechecks the approval and verifies the SHA-256 of the private executable copy. It clears the inherited environment and supplies a temporary working directory, `HOME` and a minimal `PATH`. **Native code runs with the service account’s OS permissions.** Use trusted code only. Removing the catalog entry blocks subsequent runs.

## Optional OpenShell backend

For an agent-managed build and sandbox lifecycle, use the [OpenShell guide](OPENSHELL.md). The following catalog alternative is for an **existing, externally managed sandbox**. It leaves provisioning, policy and cleanup to the administrator.

For a sandboxed worker, install and configure [NVIDIA OpenShell](https://docs.nvidia.com/openshell/latest/how-it-works/sandboxes/overview) separately. Set up a running sandbox, review its network and filesystem policy and place the approved worker at `/workspace/worker` inside it. The service needs the CLI on its PATH and a configured default gateway accessible from its home directory. A separate catalog entry such as `boxed-reviewer.json` selects the sandbox.

```json
{"repo":"https://example.org/team/reviewer","revision":"reviewed-build","backend":"openshell","sandbox":"review-box"}
```

Use the same plan, install and run calls with `backend` set to `openshell`. The adapter passes task text through stdin to `openshell sandbox exec --no-login-shell -n review-box -- /workspace/worker`. There is no fallback to native execution. The sandbox administrator controls the worker contents, isolation, state and gateway. Useless OS does not create or attest the sandbox. The prebuilt adapter test uses a stand-in CLI. The managed build path has separate [live verification](CURRENT_STATUS.md).
