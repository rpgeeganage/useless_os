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
| Features | Expand an [A2C capability](DEBIAN_AGENT_API.md) to inspect advertised actions and limits for the operator’s A2C channel. A named caller must discover its own tools. Expand **Hardware capacity and feature flags** for device limits and operator overrides. |
| Factory | [Monitor jobs](#monitor-the-factory), verify runtime connectivity, open configured dashboards and recover incomplete cleanup. |
| Agents | Check the listener, protocol paths, named callers and permitted [local deployments](AGENT_DEPLOYMENT.md). Use one enrollment per agent for [separate workspaces](LIMITS.md#isolation-between-agents). Approve pairing locally. Revoking an enrollment ends its access. |
| Device | Review provider settings, [evaluation collection](ONLINE_EVAL.md), guests and device health. Collection is opt-in. |

**Device online** means the status request succeeded. **Last seen** marks retained information after a failed refresh. The action profile compares permitted names and the guest limit against the standard profiles. Check the installed policy for filesystem, network and driver rules.

In Talk, try “Write report.txt with the result.” For a recognized output name in the operator workspace root, the server checks the file before and after the turn. **Earlier report** means it was already present. **Report found** means a new nonempty file appeared. Inspect the contents in Files. A failed check, an empty file and a missing file have separate states. These observations cannot establish authorship or correctness. [A2A job checks](HOW_IT_WORKS.md) are separate.

### Monitor the factory

Start with **Delivery health** for programs needing attention. A paused canary sends all requests to the stable release. Check the sample deadline before an authorized rollback. Check the environment, the last observed service database and the most recent [restore drill](FACTORY_APPLICATIONS.md#recovery-and-portability). The backup and schedule rows reflect recent observations. A successful drill verifies the stored records. Use `factory.negotiate` to check current connectivity. Review timer blockers, recommended actions, sample counts, slow calls and daily reservations. Check when the service status was observed and how each incident ended. This operator panel shows up to 32 program and caller combinations. [Agents read their own records directly](FACTORY_CONTINUITY.md#measure-a-canary-and-recover). Reconfirm authority after settings change.

Open **Program activity** to see [factory programs](FACTORY_AUTONOMY.md), current release health, the canary percentage, recent completion groups and the stage that took the most time. Select a stage to inspect a job still in the recent window. A job can show private case timing, integration counts, mutation detections and shared cache status without showing case data.

When enabled, **Factory health → Download metrics · JSON** saves the displayed operator snapshot. It includes numeric aggregates over up to 64 jobs and 32 operations across callers. It excludes the table rows and their names. Check `observed_ms` on paused or stale views. Paired agents [export their own scoped metrics](FACTORY_HOWTOS.md#export-factory-metrics).

Open **Factory health** to see verified jobs with clear cleanup, queue and execution p95, recoveries, cleanup issues, delayed exports and estimated cost. This summarizes the recent window before search and filters. Missing prices stay unpriced. Select a job for its worker coverage and reviewer votes when configured. An agent can read the same [metrics](FACTORY_OPERATIONS.md#observe-and-validate) through `factory.jobs` for its enrollment. Only local operators can inspect all callers with `factory.monitor`.

Sign in as the operator and open **Factory**. Use **Check runtime** to probe the default engine. On devices with discovery and onboarding permission, select a container, gateway, gVisor or microVM to probe that [isolation profile](ISOLATION.md) instead. Selecting a route clears the last result. Only pressing the button probes the engine. It creates no job and leaves the default unchanged. This checks operator access. The agent checks its own caller with `factory.onboard`. Compare Requested isolation in the job details with the recorded backend. A runtime label alone cannot verify a guest boot. Expand **Runtime details** for Python opt-ins, model mode and registered environments. A registration records the last known phase. Docker checks that the image is present and has no declared volumes. Kata also checks registration. Probes do not start a new sandbox. The capacity line shows the live execution limit and total admission limit including waiting jobs. See [runtime setup](OPENSHELL.md#prepare-the-device) if a check fails.

Filter the 64 most recently updated jobs by state or search by caller, name, tool, runtime, requested isolation, stage or issue. **Needs attention** includes interrupted jobs, failed checks, unconfirmed cleanup and incomplete telemetry delivery. A completed job can appear here with **Export queued** or **Check export**. Inspect the collector before taking any action on the job. An export problem leaves its verification result intact. Select a job for UTC timestamps, stage durations, attempts, answer verification and cleanup. [Workflows](FACTORY_WORKFLOWS.md) also show independent verification, the configured attempt limit and telemetry delivery when enabled. **Pause updates** holds the view while work continues. A missing verification means there was no expected-answer check. The original caller uses `factory.status` for full test output, code and results.

Job details include agent calls, optional estimated cost in USD, declared dependency count, partial inventory warnings, recovery count and export state when available. The runtime panel shows pending exports. For [interrupted verification](FACTORY_HOWTOS.md#recover-an-interrupted-job), give the original caller a chance to request `factory.resume`. Retrying cleanup discards a saved candidate. Only the submitting scope can continue the work.

Use the offered action and confirm once to request cancellation between stages or retry incomplete cleanup. Refresh to verify the outcome. If an operation is unavailable, check the current state and [operator policy](POLICY.md#allow-list). Jobs from revoked enrollments appear under **Former caller**. The job name is visible to operators, so keep secrets out of names.

The same view is available via `useless do factory.monitor`. Use `useless do factory.intervene <id> --text cancel` or `--text cleanup` only when that operation is offered. A queued cancellation can appear before its final outcome. Paired agents use `factory.jobs`, `factory.status` and `factory.cancel` for their own jobs.

#### Connect dashboards

A maintainer can add up to eight trusted web tools in `factory/interfaces.json` in the device state directory. The file is optional and limited to 16 KiB. For example, replace these example URLs with reachable dashboards you operate.

```json
[
  {"label":"Runtime dashboard","url":"https://runtime.example.org/"},
  {"label":"Metrics","url":"https://metrics.example.org/factory"}
]
```

Links appear in **Factory** and open in a new tab with their own sign-in. Use HTTPS or HTTP on browser loopback. Loopback points to the machine running the browser. Do not include credentials, tokens, queries or fragments. No port, proxy or login is created. An invalid list disables all links and displays a warning.

For OpenShell, the console provides the runtime probe and registration view directly. The [upstream terminal dashboard](https://github.com/NVIDIA/OpenShell/blob/main/deploy/man/openshell.1.md) runs with `openshell term` on a configured client. The browser console does not expose a host terminal. Add a web dashboard link if you operate one.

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

Read `tier`, `limited` and `notice`. See [hardware thresholds and feature flags](FEATURES.md) to interpret a pause, set a parallelism limit or correct invalid device settings. **Features** shows the hardware assessment. Check [policy](POLICY.md) as well. For example, a full-capacity machine running the restricted bench profile still cannot download a file. [Tier thresholds](architecture.md#capacity-ranks)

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
