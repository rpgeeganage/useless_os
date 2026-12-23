# Learn Useless OS

This page is the start-here map for a person or an external agent. It states what the current working tree does, how to start it, how the first passphrases work, and how to verify the device.

The first job is a bench investigation: ask why a test failed and retrieve a report backed by the log. Dry-run the fixtures with `python3 examples/bench/client.py --dry-run`. A stub echo is not a bench result. A live Qwen investigation is UNRUN. Reset a disposable home by stopping leftover processes and deleting that throwaway directory.

The documentation set is listed in [Documentation](INDEX.md). If a behavior is not in [How Useless OS works](HOW_IT_WORKS.md), this cut does not implement it.

## 1. What this OS is

Useless OS is an experimental agent-first appliance. Debian stays underneath. The `useless` binary is the body. One resident owning mind answers the operator. The console and the web page are prompts. They are not shells.

```mermaid
flowchart LR
  Person["Person"] --> Prompt["Console or web prompt"]
  Agent["External agent"] --> Doors["A2A / ACP / A2C"]
  Prompt --> Owner["Owning mind"]
  Doors --> Owner
  Doors --> Body["Typed body"]
  Owner --> Body
  Body --> Gate["Policy and capacity"]
  Gate --> Debian["Debian underneath"]
```

| Rule | Meaning |
|---|---|
| Language is not authority | The body does not parse the user sentence |
| Skills are advice | The mind reads `SKILL.md`. Policy still decides |
| Trusted source only | Prompt, policy, skills, LLM manifest, and model load from the signed trusted directory |
| One mind | Console, web, `intend`, A2A, and ACP share the same owner history |
| Typed body | Every machine job is a named action such as `file.read` or `health.read` |

## 2. Initial passphrases

This cut ships with **no factory passphrase**. First boot does not invent a caller passphrase. On localhost, caller authentication stays off until someone turns it on. A web listener that is not localhost, including Docker, ISO, and Pi on `0.0.0.0:8787`, requires authentication immediately. Until a passphrase is stored and `auth.enable` runs, protected paths return 401.

There are four secrets an operator may set. None of them has a default value.

| Secret | First-boot state | How to set the first value | Where it is used |
|---|---|---|---|
| Caller passphrase | No default. Localhost auth off until enabled. Public web listen requires auth immediately | `secret.ask auth`, then `auth.enable`. Or set `USELESS_AUTH_PASSPHRASE` before `auth.enable` | CLI console, web login, and protected HTTP doors |
| Caller token | None issued | After auth is on: `caller.add NAME`, or `POST /api/login` with `caller` | One external agent. Separate from the operator web cookie |
| Vault passphrase | Encryption off | `secret.ask vault`, then `crypt.enable`. Or set `USELESS_VAULT_PASSPHRASE` | Vault unlock after boot |
| Wi-Fi passphrase | None stored | Chat: `secret.ask wifi`. Another agent: A2C `secret.store` with target `wifi` | `wifi.join` |
| SMTP password | None stored | Chat: `secret.ask smtp` after `mail.setup`. Another agent: A2C `secret.store` with target `smtp` | Internet `mail.send` |

`secret.ask` targets are `frontier`, `wifi`, `vault`, `auth`, and `smtp`. The default target is `frontier`.

Do not paste a passphrase, password, or API key into the chat. The body captures those values. The mind never receives them.

`secret.ask` reads the value as follows:

1. During a console, web, `intend`, A2A, or ACP turn, the resident owner waits. The console or the web Talk form asks for the value. The mind never sees it.
2. For `useless do secret.ask` on a terminal, the body hides the typed line.
3. If stdin is not a terminal and the target is `frontier` and `USELESS_FRONTIER_KEY` is set, that environment value is used.
4. Otherwise `useless do secret.ask` reads one line from stdin.

On a scripted check, pipe the secret and keep `USELESS_FRONTIER_KEY` unset.

Another agent configures Wi-Fi and SMTP on A2C. It calls `wifi.list`, `wifi.status`, `secret.store` with target `wifi`, and `wifi.join`. For mail it calls `mail.setup`, `mail.status`, and `secret.store` with target `smtp`. `secret.store` never returns the value. Guests still cannot do this. Chat uses `secret.ask`, not `secret.store`.

Vault encryption is nice-to-have. It stays off when the machine has less than 6 GiB RAM or fewer than 2 CPUs. Caller authentication stays available on a smaller machine, because a public web listener requires it.

### Turn on the first caller passphrase

Use a throwaway home so a development `var/` stays untouched:

```sh
SMOKE=$(mktemp -d /tmp/useless-learn-XXXXXX)
cargo run -- --home "$SMOKE" --trusted trusted init
cargo run -- --home "$SMOKE" boot
cargo run -- --home "$SMOKE" do auth.status
printf 'choose-a-passphrase\n' | cargo run -- --home "$SMOKE" do secret.ask auth
cargo run -- --home "$SMOKE" do auth.enable
cargo run -- --home "$SMOKE" do auth.status
```

Expected:

```text
caller authentication is off
caller passphrase stored
caller authentication is on
caller authentication is on
```

Then:

1. `useless --home "$SMOKE" console` prints `Caller passphrase:` and waits.
2. The web page asks for the passphrase, posts it to `/api/login`, and keeps a `useless_web` HttpOnly cookie.
3. Later HTTP calls send that cookie or `Authorization: Bearer <token>`.
4. An external agent can log in with `{"passphrase":"...","caller":"desk-agent"}` and receive its own token.
5. A wrong passphrase fails. The mind does not answer.

On localhost, until `auth.enable` runs, anyone who can reach the console or the web port can talk to the mind. Docker, ISO, and Pi images listen on `0.0.0.0:8787`. Those public listeners refuse protected paths until the first caller passphrase is stored and authentication is on.

These local owner commands do not ask for the caller passphrase: `do`, `intend`, `acp` on stdio, `boot`, and `status`.

Stop the leftover owner in that throwaway home when the check is done. The pid is in `$SMOKE/owner.pid`.

## 3. Start the device

| Place | Command | Mind |
|---|---|---|
| Host | `cargo run -- init && cargo run -- boot && cargo run -- console` | `stub` |
| Host web | `cargo run -- web` then open `http://127.0.0.1:8787` | `stub` |
| Docker | `docker run --rm -it --platform linux/arm64 --memory 8g useless-os:cli` | Local Qwen3 4B |
| Docker web | `docker run --rm --platform linux/arm64 --memory 8g -p 8787:8787 useless-os:cli web` | Local Qwen3 4B |
| ARM64 ISO | Boot `image/cache/useless-os-arm64.iso` | Local Qwen3 4B |
| Persistent VM disk | Boot `image/cache/useless-os-arm64.img` | Local Qwen3 4B |

Give Qwen machines at least 8 GiB of memory for the full feature rank. The first boot hashes the model. An ISO owner service waits up to 15 minutes.

Full operator steps: [Guide](GUIDE.md). Images: [Docker](DOCKER.md) and [Image](IMAGE.md).

## 4. Talk to the mind

Say what you want. Examples:

- `what can you do`
- `goto my home folder`
- `remember that Ada likes tea`
- `I want wget`
- `build an agent that keeps notes`
- `require a caller passphrase`

`quit` or `exit` closes the CLI console. Those words do not close the web page.

On the host stub, `intend "what can you do"` replies `stub heard: ...`. That proves the owner loop. Ordinary-language jobs need the Qwen image.

## 5. Functionality map

The signed catalog has 92 Agent Skills. `skill.list` prints one `name: description` line per skill. The full skill list is in [Skills](SKILLS.md). The typed action list is in [CLI](CLI.md).

| Area | What the device can do |
|---|---|
| Files and folders | Read, write, append, copy, move, find, stat, pack, unpack, download, change folder |
| Desktop | Browse a page on this device and stream it to the viewer, camera, screenshot, show a picture, sound, clipboard, removable disk |
| Machine facts | Time, health, disk, network, processes, services, connections, users, logs |
| Packages | Search Debian, show the trusted download source, install after the user agrees |
| Memory | World facts, SQLite agent memory, reminders, calendar, local and internet mail |
| Scripts and code | Unconfined `script.run`. Jailed Python 3 and JavaScript through `code.write` and `code.run` |
| Guests | Build, tell, list, and kill a named guest agent |
| Sentinel | Patrol, watch guest, device-connect notices, capacity notice |
| Later world | Wi-Fi list and join, speech, vault encryption, caller authentication, peer devices |
| Companion | Flipper Zero list, status, storage, GPIO, NFC, IR, Sub-GHz, HID, and remote console |
| Frontier | Store a key with `secret.ask frontier`. `mind.enhance` is extra help. It does not replace the local mind |
| External agents | A2A and ACP talk to the mind. A2C runs typed body actions. No remote shell. The web Agents panel shows the channel and can issue a caller token |
| Features | The web Features tab lists which capacity features are on |

Capacity ranks turn later features off when RAM, CPU, or disk is short. The console names the limited features.

A guest keeps a reduced policy. Guests may use files, world facts, SQLite memory, reminders, calendar, and mail send and read. Delegated `script.run` and `code.run` stay off. Guests cannot build other agents, store secrets, set SMTP, install packages, join Wi-Fi, speak, encrypt the vault, turn on caller authentication, talk to peers, or use the Flipper. A named caller token cannot use operator `/api/*` routes.

## 6. Call the device as an external agent

The web listener serves three doors. When caller authentication is required, these paths stay public:

- `GET /`
- `GET /app.css`, `/app.js`, `/logo.svg`, `/vendor/wterm.js`, `/vendor/wterm.css`
- `GET /api/hello`
- `POST /api/login`
- `GET /.well-known/agent-card.json`

Every other path, including `/api/agent`, `/a2a`, `/acp`, `/a2c`, and `/a2c/tools`, then needs the login cookie or Bearer token.

### Discover

```sh
curl -sS http://127.0.0.1:8787/.well-known/agent-card.json
curl -sS http://127.0.0.1:8787/api/hello
```

`/api/hello` includes `auth_required`. If that flag is true:

```sh
curl -sS -c /tmp/useless.jar -H 'Content-Type: application/json' \
  -d '{"passphrase":"choose-a-passphrase"}' \
  http://127.0.0.1:8787/api/login
```

Use the cookie or the returned token on later calls.

### A2A: ask the owning mind

A2A protocol version is `1.0`. `POST /a2a` accepts JSON-RPC `SendMessage`, `GetTask`, `ListTasks`, and `CancelTask`, plus the aliases `message/send`, `tasks/get`, `tasks/list`, and `tasks/cancel`. A body with `message` and no `method` is treated as send.

```sh
curl -sS -H 'Content-Type: application/json' \
  -d '{"jsonrpc":"2.0","id":1,"method":"SendMessage","params":{"message":{"role":"ROLE_USER","parts":[{"text":"what can you do"}]}}}' \
  http://127.0.0.1:8787/a2a
```

This cut finishes the owner turn before it replies. A successful send stores a task with `TASK_STATE_COMPLETED` under `mind/a2a/`, bound to the creating caller. `GetTask` and `ListTasks` hide another caller's task. The operator token can see every task. `CancelTask` succeeds only while a task is still in progress. A finished task returns `task is not cancelable`. The remote mind may use the guest subset minus `script.run`. It cannot join Wi-Fi, install packages, or run `script.run`. Those jobs stay on the local operator surfaces, or on A2C for Wi-Fi and SMTP config.

If caller authentication is on, add `-b /tmp/useless.jar` after login.

### ACP: drive one session

ACP protocol version is `1`. Methods are `initialize`, `authenticate`, `session/new`, `session/prompt`, and `session/cancel`. The initialize reply advertises no terminal and no MCP.

Stdio:

```sh
printf '%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1}}' \
  '{"jsonrpc":"2.0","id":2,"method":"session/new","params":{}}' \
  | cargo run -- acp
```

A later `session/prompt` needs the `sessionId` from `session/new` and a `prompt` string. An unknown session is refused. HTTP uses the same methods at `POST /acp`. Session ids are stored under `mind/acp/` with the creating caller. `session/cancel` needs that same `sessionId`. Stdio ACP is a local command. It does not ask for the web caller passphrase. It still uses the remote mind list.

### A2C: use the typed body

A2C protocol version is `0.2.0`. `HANDSHAKE` returns `HANDSHAKE_ACK` and the reduced tool list. `ACTION` takes `tool` plus `args.target` and `args.text`. `GOODBYE` and `CANCEL` close the request. `GET /a2c/tools` returns the same reduced list.

```sh
curl -sS -H 'Content-Type: application/json' \
  -d '{"type":"HANDSHAKE","seq":1,"session_id":"learn"}' \
  http://127.0.0.1:8787/a2c

curl -sS -H 'Content-Type: application/json' \
  -d '{"type":"ACTION","seq":2,"session_id":"learn","tool":"time.read","tool_call_id":"t1","args":{}}' \
  http://127.0.0.1:8787/a2c
```

Another agent configures Wi-Fi without chatting:

```sh
curl -sS -H 'Content-Type: application/json' \
  -d '{"type":"ACTION","seq":3,"session_id":"learn","tool":"secret.store","tool_call_id":"w1","args":{"target":"wifi","text":"wifi-passphrase"}}' \
  http://127.0.0.1:8787/a2c

curl -sS -H 'Content-Type: application/json' \
  -d '{"type":"ACTION","seq":4,"session_id":"learn","tool":"wifi.join","tool_call_id":"w2","args":{"target":"RealSSID"}}' \
  http://127.0.0.1:8787/a2c
```

The handshake list includes those tools when the signed policy allows them. The reply never contains the passphrase. Replace the example values. Do not put a real passphrase in chat.

The reduced list starts from the guest action list, drops `script.run`, and adds owner Wi-Fi and SMTP config tools: `wifi.list`, `wifi.join`, `wifi.status`, `mail.setup`, `mail.status`, `secret.store`, and `secret.status`. It still includes jailed `code.write` and `code.run`. `shell`, `script.run`, and any undeclared tool return `TOOL_NOT_FOUND`. A denied action returns `PERMISSION_DENIED`. The signed policy is consent for this cut. There is no interactive approval UI. Remote callers cannot change policy, read secret values, install packages, or kill the owner.

## 7. Verify the cut

A person or an agent can check the current tree with these steps. Host `intend` proves the stub loop only.

```sh
cargo test
SMOKE=$(mktemp -d /tmp/useless-learn-XXXXXX)
cargo run -- --home "$SMOKE" --trusted trusted init
cargo run -- --home "$SMOKE" boot
cargo run -- --home "$SMOKE" do skill.list | wc -l
cargo run -- --home "$SMOKE" do capacity.read
cargo run -- --home "$SMOKE" do time.read
cargo run -- --home "$SMOKE" do auth.status
cargo run -- --home "$SMOKE" do memory.write person:ada --text "likes tea"
cargo run -- --home "$SMOKE" do code.write hello.py --text "print('hello-code')"
cargo run -- --home "$SMOKE" do code.run hello.py
```

Expected host results:

| Check | Result |
|---|---|
| `cargo test --locked --no-fail-fast` | Last recorded run on 2026-12-23 passed. See [Test](TEST.md) |
| `skill.list` | 92 catalog lines |
| `auth.status` before enable | `caller authentication is off` |
| `memory.write` | `remembered person:ada` |
| `code.run hello.py` | `hello-code` |

Then start `web` on that same home and confirm:

1. `GET /api/hello` returns the banner and `auth_required`.
2. `GET /.well-known/agent-card.json` names Useless OS and `/a2a`.
3. `POST /a2c` `HANDSHAKE` returns `HANDSHAKE_ACK` and no `shell`. When policy allows them, the list includes `wifi.join`, `mail.setup`, and `secret.store`.
4. After the first caller passphrase is enabled, `POST /a2a` and `POST /a2c` return 401 until login. The A2A card stays public.
5. Open the web page on Talk. Use the Features and Agents tabs. `GET /api/features` lists each capacity feature as on or off. `GET /api/agents` names the A2A, ACP, and A2C doors. After authentication is on, Agents can issue a caller token. The token is shown once. Click the caller name to revoke it.

```sh
cargo run -- --home "$SMOKE" web --listen 127.0.0.1:8788
```

Stop the web process and the owner pid in `$SMOKE/owner.pid` when the check is done.

Host stub checks do not prove live SMTP, a real Wi-Fi join, or ISO and Pi boot. Run those next. Full commands are in [Test](TEST.md#4-live-smtp-real-wi-fi-join-and-iso-and-pi-boot).

### Live SMTP

Do not write `mail.stub`. That file keeps the letter on the device.

```sh
cargo run -- --home "$SMOKE" do mail.setup smtp.example.com --text "user@example.com from@example.com"
printf 'smtp-password\n' | cargo run -- --home "$SMOKE" do secret.ask smtp
cargo run -- --home "$SMOKE" do mail.status
cargo run -- --home "$SMOKE" do mail.send dest@example.com --text $'useless live smtp\nhello from this device'
```

Replace the host, user, from address, password, and recipient with a real mail account. Success is `sent internet mail to dest@example.com`. Then confirm the letter arrived in that inbox. A missing password returns `set the smtp password with secret.ask smtp`. This live send has not been recorded on this Mac.

### Real Wi-Fi join

Do not write `wifi.stub`. That file fakes the join.

```sh
cargo run -- --home "$SMOKE" do wifi.list
printf 'wifi-passphrase\n' | cargo run -- --home "$SMOKE" do secret.ask wifi
cargo run -- --home "$SMOKE" do wifi.join "RealSSID"
cargo run -- --home "$SMOKE" do net.status
```

Use a real network name and passphrase that this machine is allowed to join. Success is `joined RealSSID`, and `net.status` should show a connected route. Host list works. A missing network is refused. A real join has not been recorded on this Mac.

### ISO and Pi boot

Build the images with [Image](IMAGE.md). The ARM64 ISO on this Mac already booted in QEMU. That boot used an earlier image. Give the VM at least 8 GiB. The first boot hashes the model and can take up to 15 minutes. After this cut, ISO web is a public listener: `/api/hello` and the A2A card stay public, and protected paths need the first caller passphrase.

```sh
mkdir -p /tmp/useless-iso-boot
cp /opt/homebrew/share/qemu/edk2-aarch64-vars.fd /tmp/useless-iso-boot/vars.fd
qemu-system-aarch64 \
  -machine virt,accel=hvf,gic-version=3 \
  -cpu host \
  -m 8192 \
  -smp 4 \
  -drive if=pflash,format=raw,readonly=on,file=/opt/homebrew/share/qemu/edk2-aarch64-code.fd \
  -drive if=pflash,format=raw,file=/tmp/useless-iso-boot/vars.fd \
  -drive if=none,id=cd0,format=raw,readonly=on,file=image/cache/useless-os-arm64.iso \
  -device virtio-scsi-pci,id=scsi \
  -device scsi-cd,drive=cd0 \
  -netdev user,id=n1,hostfwd=tcp:127.0.0.1:18787-:8787 \
  -device virtio-net-pci,netdev=n1 \
  -device virtio-rng-pci \
  -nographic \
  -serial mon:stdio
```

A successful boot serves `http://127.0.0.1:18787/api/hello` and the A2A card. The same QEMU shape boots `image/cache/useless-os-arm64.img` from a virtio disk. x86_64 ISO boot and Raspberry Pi boot are still separate checks. Flash `image/cache/useless-os-pi-arm64.img` to a Pi 4 or Pi 5, wait for the owner, then open port 8787.

Known gaps are in [Limits](LIMITS.md).

## 8. Read next

| Need | Page |
|---|---|
| Operator steps | [Guide](GUIDE.md) |
| Complete behavior | [How Useless OS works](HOW_IT_WORKS.md) |
| Commands and actions | [CLI](CLI.md) |
| Skill catalog | [Skills](SKILLS.md) |
| Policy | [Policy](POLICY.md) |
| Files on disk | [State](STATE.md) |
| Live SMTP, real Wi-Fi join, ISO and Pi boot | [Test](TEST.md#4-live-smtp-real-wi-fi-join-and-iso-and-pi-boot) |
| What is missing | [Limits](LIMITS.md) |
| Environment variables | [How Useless OS works](HOW_IT_WORKS.md) |
