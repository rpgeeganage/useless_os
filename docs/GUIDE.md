# Operator guide

[Useless OS](../README.md) · [Docs](INDEX.md) · [First boot](LEARN.md) · [Command reference](CLI.md) · [Troubleshooting](HOW_IT_WORKS.md#10-failure-behavior)

**Before a shift, check three things.** Which profile did you start? Which actor owns the files? Is the model ready? Those answers explain most surprises.

## 1. Choose a machine

| Starting point | Use it to | Next step |
| --- | --- | --- |
| Laptop, no model | Try storage and policy with the development stub | [Create a demo home](LEARN.md#1-what-this-os-is) |
| Core container | Run direct actions without weights, then choose whether to connect a provider | [Build Core](DOCKER.md#build-core) |
| Local development container | Give Qwen a plain-language task | [Run the appliance](DOCKER.md) |
| Restricted bench | Evaluate evidence and report quality | [Check prerequisites](LIMITS.md#restricted-bench-profile) · [Try run 27](../examples/bench/README.md) |
| ISO, persistent VM disk or Pi | Check a bootable device | [Build and verify](IMAGE.md) |

## 2. Start on the host

Use the `DEMO` shell variable from [first boot](LEARN.md#1-what-this-os-is). Run each example from the repository root. Inspect the installed bundle before starting a conversation.

```sh
target/debug/useless --home "$DEMO/home" status
target/debug/useless --home "$DEMO/home" llm-status
target/debug/useless --home "$DEMO/home" do boot.recovery
target/debug/useless --home "$DEMO/home" console
```

Type `quit` or `exit` to close the console. To send a single prompt use `intend "What can you do?"`. A stub response confirms the owner received the prompt. For a direct storage test use `do`.

## 3. Start the Docker appliance

Use [Docker](DOCKER.md) to build a specific profile, start the web service and enroll the operator. Bench uses [local enrollment](DOCKER.md#enroll-bench-callers) on the device. Keep the host port on loopback during local experiments. Check `/api/hello` for authentication requirements and [model state](LLM.md#readiness) before requesting a report.

### Web console

On current `main`, [start the listener](LEARN.md#3-start-the-device) and open the operator console. Agents can work with the browser closed. The [public demo](https://useless-os.github.io/#demo) uses scripted examples and has no device access.

| View | What to check |
| --- | --- |
| Talk | The host stub echoes ordinary prompts. Core accepts direct requests such as `disk.read`. A remote provider can receive prompts and tool results. |
| Desktop | Open a URL on the device or request a capture. Close stops frame requests. A denied or unavailable source stays unavailable. |
| Files | Browse the operator workspace. Select a text file for a read-only preview. Use **Refresh** to read it again. Named caller files stay in their own workspaces. |
| Features | Expand an [A2C capability](DEBIAN_AGENT_API.md) to inspect advertised actions and limits for the operator’s A2C channel. A named caller must discover its own tools. Expand **Hardware capacity** for the separate machine assessment. |
| Agents | See recent operator job stages and cleanup. Named callers inspect their own jobs with `factory.jobs` and `factory.status`. Check [factory prerequisites](SOFTWARE_FACTORY.md), [OpenShell diagnostics](OPENSHELL.md#limits-and-recovery), the listener, protocol paths, named callers and permitted [local deployments](AGENT_DEPLOYMENT.md). Use one enrollment per agent for [separate workspaces](LIMITS.md#isolation-between-agents). Approve pairing locally. Revoking an enrollment ends its access. |
| Device | Review provider settings, [evaluation collection](ONLINE_EVAL.md), guests, operator prompts and device facts. Collection is opt-in. |

**Device online** means the status request succeeded. **Last seen** marks retained information after a failed refresh. The action profile compares permitted names and the guest limit against the standard profiles. Check the installed policy for filesystem, network and driver rules.

In Talk, try “Write report.txt with the result.” For a recognized output name in the operator workspace root, the server checks the file before and after the turn. **Earlier report** means it was already present. **Report found** means a new nonempty file appeared. Inspect the contents in Files. A failed check, an empty file and a missing file have separate states. These observations cannot establish authorship or correctness. [A2A job checks](HOW_IT_WORKS.md) are separate.

## 4. Talk to the mind

Start in **Talk**. On a development device with a ready Local or Remote provider, work through a small handover.

1. Stage [handover.txt](../examples/bench/handover.txt) in the operator workspace.
2. Ask “Which job is still open? Write only that job to a new file called next.txt.”
3. Open **Files** and read `next.txt`. The one open job is to replace the blue USB cable.

A file staged through a named A2C account belongs to that account. For that workflow, ask via A2A using the same enrollment. [See the full example](../examples/bench/README.md#follow-the-file).

## 5. Files, desktop, and packages

| Task | Operator controls | How to verify it |
| --- | --- | --- |
| Find a report | `dir.pwd`, `dir.list`, `file.stat` and `file.read` | Check identity, relative path and contents. |
| View a page | **Desktop → Browse** | A device browser supplies frames when available. Check the URL and device tools. |
| Inspect devices | **Device**, `event.list` and `usb.list` | Check that the expected device is present. The Flipper is a companion. |
| Review a package | `do pkg.search NAME` | Inspect the archive and version. A model-proposed installation has a [separate local decision](CLI.md#package-decisions). |

The development container runs as an unprivileged user. Package lookup and permission to install system files are different checks. Avoid promising installation based on the preview.

## 6. Memory, calendar, mail, and scripts

On a disposable development home, these local actions add a note, search it, create a calendar item and send a local message.

```sh
target/debug/useless --home "$DEMO/home" do memory.write person:ada --text "likes tea"
target/debug/useless --home "$DEMO/home" do memory.find tea
target/debug/useless --home "$DEMO/home" do calendar.add handover --text "1h check the report"
target/debug/useless --home "$DEMO/home" do mail.send owner --text "Report ready for review"
```

Memory uses SQLite. World facts also have a JSON mirror. Local mail stays on the device. A recipient containing `@` selects the internet mail path. [Test SMTP deliberately](TEST.md#live-smtp).

**Local execution** · The operator can call `do script.run` directly when permitted. It runs an unconfined user process. Direct `code.write` and `code.run` support Python and JavaScript with platform-specific write restrictions. Models, guests and protocol clients cannot run these interpreters.

## 7. Read the capacity notice

```sh
target/debug/useless --home "$DEMO/home" do capacity.read
```

Read `tier`, `limited` and `notice`. **Features** shows the hardware assessment. Check [policy](POLICY.md) as well. For example, a full-capacity machine running the restricted bench profile still cannot download a file. [Tier thresholds](architecture.md#capacity-ranks)

## 8. Devices and services

| Goal | What you need on development |
| --- | --- |
| Wi-Fi | A visible wireless interface and NetworkManager or macOS network tools. Set the secret locally before [testing a join](TEST.md#real-wi-fi-join). |
| Speech | Playback tools, or a microphone, recorder and recognizer for listening. |
| SMTP | Server, sender, account, password and a recipient you control. |
| Lock memory | Back up the home first. Use `secret.ask vault` and `crypt.enable` through local `do`. Confirm `crypt.status` and test recovery. |
| Add a caller | [Enroll locally](LEARN.md#2-initial-passphrases) and issue a named token. |
| Work with a peer | Inspect the address and authentication. `peer.login` stores a named caller token and `peer.tell` requests an A2A turn. |

Hardware stubs can exercise the code path locally. [State](STATE.md#test-fixtures) lists the files that change behavior.

## 9. Build a guest agent

Use a fresh name on a development device. The following starts one helper and stops that same helper.

```sh
target/debug/useless --home "$DEMO/home" do guest.build helper --text "keep shift notes"
target/debug/useless --home "$DEMO/home" do guest.tell helper --text "What is your job?"
target/debug/useless --home "$DEMO/home" do guest.list
target/debug/useless --home "$DEMO/home" do guest.kill helper
```

A guest has a separate workspace, policy, memory and history. Its saved permissions are checked against current policy. On the host, expect a stub turn. Bench permits zero guests.

## 10. Choose the provider

Open **Device** and check the mode, endpoint and model. With Remote selected, the next conversation can send prompts and tool results to that service. Use a disposable example and review the destination before entering a key. [Set up Remote](LLM.md#configure-remote) · [Check readiness](LLM.md#readiness)

## 11. Stop and reset

- Exit the console with `quit`. Stop a foreground web listener with Ctrl+C.
- Stop only the guests created for the experiment. A resident owner can outlive the client. Inspect its PID and command first.

```sh
ps -p "$(cat "$DEMO/home/owner.pid")" -o pid=,command=
```

If that process belongs to this demo, stop it through its supervisor or send the verified process a normal termination signal. Check for a remaining model child. A stale PID can belong to a different program.

For a new experiment, create another disposable pair of directories. No deletion is required. For a real device, follow [backup and restore](STATE.md#backup-and-restore).
