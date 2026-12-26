# First boot and first caller

[Useless OS](../README.md) · [Docs](INDEX.md) · [Operator guide](GUIDE.md) · [Protocol examples](#6-call-the-device-as-an-external-agent)

**Goal** · Boot an isolated development device, give it a file, then let a named client discover what it can do. For an offline walkthrough, start with [the camera that recovered](../examples/bench/README.md).

## 1. What this OS is

The owner is a resident agent. You send it a prompt through the console, web page or a protocol. The runtime also accepts direct actions, such as `file.read`, that need no model decision. Debian provides the appliance environment. You can try the development stub on a Mac or Linux host first.

From the repository root, run these commands in one terminal. If you already created `DEMO` in the [README](../README.md#try-the-development-host), reuse it and skip the first block.

```sh
cargo build --locked
DEMO=$(mktemp -d)
cp -R trusted "$DEMO/trusted"
target/debug/useless --home "$DEMO/home" --trusted "$DEMO/trusted" init
target/debug/useless --home "$DEMO/home" boot
```

You should see `initialized` and then `booted` with a hash. The private copy matters because initialization writes `bundle.sig` into the trusted directory. Keep this terminal open. The path variable belongs to this shell.

```sh
target/debug/useless --home "$DEMO/home" do file.write shift.txt --text "Check the disk before run 29."
target/debug/useless --home "$DEMO/home" do file.read shift.txt
```

The second command should return the note. This file belongs to the local operator. A new named client will have a different workspace.

## 2. Initial passphrases

**There is no factory passphrase.** The steps below are for development. On a restricted bench, [use local `enroll`](DOCKER.md#enroll-bench-callers). That command works outside the action list, which omits `auth.enable` and `caller.add`.

A fresh host listener on `127.0.0.1`, `localhost` or `::1` permits unauthenticated development access. A public bind requires authentication from the start. Enroll locally before putting a reverse proxy in front of a loopback listener. Keep the device on HTTP. Terminate TLS on the proxy, then confirm that an unauthenticated protected request still returns 401 through HTTPS.

### Turn on the first caller passphrase

Use the terminal's hidden input prompt. Leave `USELESS_AUTH_PASSPHRASE` unset when using the stored value. An explicit environment value takes precedence.

```sh
target/debug/useless --home "$DEMO/home" do auth.status
target/debug/useless --home "$DEMO/home" do secret.ask auth
target/debug/useless --home "$DEMO/home" do auth.enable
target/debug/useless --home "$DEMO/home" do auth.status
```

The status changes from `caller authentication is off` to `caller authentication is on`. Enabling writes the verifier, removes the temporary passphrase input and invalidates the old operator web token. Use `auth.status` to check enrollment.

### Issue one named token

```sh
target/debug/useless --home "$DEMO/home" do caller.add bench-reader
target/debug/useless --home "$DEMO/home" do caller.list
```

Keep only the value after `token` in private storage. Issuing the name again rotates this token. Use `do caller.revoke bench-reader` when you are finished. See [account lifetime](POLICY.md#caller-routes).

| Need | Direct operator action |
| --- | --- |
| Sign into the console or web UI | `secret.ask auth` followed by `auth.enable` |
| Lock the owner memory database | `secret.ask vault` followed by `crypt.enable`. Read [state and recovery](STATE.md) first. |
| Join a permitted Wi-Fi network | `secret.ask wifi` before `wifi.join` |
| Set an SMTP password | `secret.ask smtp` after `mail.setup` |
| Configure optional external assistance | `secret.ask frontier`. Check [the provider settings](LLM.md) first. |

Use `do secret.ask TARGET` locally. Keep passwords, keys and tokens out of chat, logs and shell history. For automated input, the command reads one line from standard input. A configured `USELESS_FRONTIER_KEY` takes precedence on non-terminal input for the frontier target only.

## 3. Start the device

```sh
target/debug/useless --home "$DEMO/home" web --listen 127.0.0.1:8787
```

Open [the local console](http://127.0.0.1:8787) in your browser and sign in with the caller passphrase. Keep this terminal running. Use another terminal for HTTP examples. If you are using a container, follow [Docker enrollment](DOCKER.md#private-bind-authentication-and-recovery) instead.

## 4. Talk to the mind

Start in **Talk**. Try “What can you do?” The host stub echoes the prompt. In Core, try `disk.read`. A free-form question needs a configured provider. With a ready Local or Remote development device, ask the agent to read a test file and write a new summary. Read back the summary to check the work.

The local CLI also accepts `console` for a conversation or `intend "What can you do?"` for one turn. Only the interactive console treats `quit` and `exit` as exit commands.

## 5. Functionality map

| You want… | Look here |
| --- | --- |
| Actions and hardware limits | [Features](GUIDE.md#web-console), `GET /a2c/tools` and `do capacity.read` |
| Available instructions | [Skill catalog](SKILLS.md) and `do skill.list` |
| Arguments for an operation | [Action catalog](CLI.md#do) |
| Files, browser frames and screenshots | **Files** and **Desktop** on development |
| Named accounts, [software factory](SOFTWARE_FACTORY.md) prerequisites, local deployment status and protocol discovery | **Agents** and [caller rules](POLICY.md#caller-routes) |
| Why a request stopped | [Approvals](CLI.md#package-decisions), [audit records](HOW_IT_WORKS.md#9-audit-log) and [limits](LIMITS.md) |

## 6. Call the device as an external agent

### Discover

```sh
curl -fsS http://127.0.0.1:8787/api/hello
curl -fsS http://127.0.0.1:8787/.well-known/agent-card.json
```

Check `auth_required`. These public routes tell you where to connect. The operator logs in through `POST /api/login` and gets an HttpOnly `useless_web` cookie and token. The client uses its own named bearer token. Supplying a caller name at login can rotate that enrollment's token, so use the token you just issued.

The card describes Useless OS as an agent. Its installed skills are guides. For a specific agent, use its own token with [`GET /a2c/tools`](DEBIAN_AGENT_API.md). Check workspace scope, permitted tools and backend availability. A new session does not separate two agents using the same enrollment.

### A2C · use a typed action

Try reading the clock without asking the model. This example prompts for a named token and uses the standard Python library. Each new operation has its own ID.

```sh
python3 - <<'PY'
import getpass
import json
import urllib.request
import uuid

url = "http://127.0.0.1:8787/a2c"
headers = {"Authorization": "Bearer " + getpass.getpass("Named token: "),
           "Content-Type": "application/json"}

def send(payload):
    req = urllib.request.Request(url, json.dumps(payload).encode(), headers)
    with urllib.request.urlopen(req, timeout=30) as response:
        return json.load(response)

hello = send({"type": "HANDSHAKE", "seq": 1, "session_id": "learn"})
assert hello["type"] == "HANDSHAKE_ACK", hello
assert any(tool["name"] == "time.read" for tool in hello["tools"])
reply = send({"type": "ACTION", "seq": 2, "session_id": hello["session_id"],
              "tool": "time.read", "tool_call_id": str(uuid.uuid4()), "args": {}})
print(reply)
PY
```

A2C `0.2.0` also exposes `GET /a2c/tools`. For a file action pass `args.target` and, on writes, `args.text`. Check the returned type and status. `GOODBYE` and `CANCEL` close a request. They cannot establish that an earlier side effect was undone.

### A2A · ask the resident agent

Send a JSON-RPC request to `POST /a2a` with the same authorization header. Use a fresh `messageId` for a new prompt.

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "SendMessage",
  "params": {
    "message": {
      "messageId": "learn-first-turn",
      "role": "ROLE_USER",
      "parts": [{"text": "What can you do?"}]
    }
  }
}
```

A2A 1.0 accepts `SendMessage`, `GetTask`, `ListTasks` and `CancelTask` as well as `message/send`, `tasks/get`, `tasks/list` and `tasks/cancel`. Keep the returned task ID. `GetTask` takes `params.id`. When you request a file, inspect [`result.task.job`](HOW_IT_WORKS.md#check-the-report) and retrieve the file, even if the task says `TASK_STATE_COMPLETED`. A terminal task cannot be canceled. To stage a real log and read the resulting file, follow the [reference client](../examples/bench/README.md#live-reference-client).

### ACP · keep an editor session

ACP version 1 accepts JSON-RPC over `POST /acp` or newline-delimited JSON on stdio. Run this from the original demo shell after stopping the foreground web listener, or use a second shell with the same `DEMO` path.

```sh
printf '%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1}}' \
  '{"jsonrpc":"2.0","id":2,"method":"session/new","params":{}}' \
  | target/debug/useless --home "$DEMO/home" acp
```

Use the returned `sessionId` in `session/prompt` with a `prompt` string. A new prompt needs a new request ID. ACP supports `authenticate` and `session/cancel`. A busy turn cannot be interrupted. Stdio still uses remote model rights. A2A and ACP also expose `handover/offer` and `handover/accept` when policy grants them.

## 7. Verify the connection

Confirm that a public card loads without credentials, an enrolled protected route rejects missing credentials, and a named token cannot use the operator's `/api/status`. Record a model result only after retrieving its output. [Test guide](TEST.md) · [Release evidence](RELEASE_READINESS.md)

## 8. Read next

[Operate the device](GUIDE.md) · [Find the files](STATE.md) · [Build an appliance](IMAGE.md) · [Understand a refusal](HOW_IT_WORKS.md#10-failure-behavior)
