# Find a skill

[Useless OS](../README.md) · [Docs](INDEX.md) · [Actions](CLI.md#do) · [Policy](POLICY.md)

**A skill is a recipe the agent can read.** An action is something the runtime can do. The name `read-file` opens the recipe with `skill.read`. The action `file.read` opens the actual file.

**Connecting from outside the device?** Start with the repository's [setup skill](../SKILL.md) and [operator guide](AGENT_SETUP.md). That skill runs on the client before pairing. Only the signed device skills below are installed by boot and available through `skill.read`.

**Need a computer first?** The [client image guides](AGENT_SETUP.md#prepare-an-image) cover source builds, GHCR pulls and verified GitHub release downloads. The device’s `download-file` transfers a file on a running computer. Use the client for release selection and verification.

The [software factory skill](../skills/software-factory/SKILL.md) routes one-off jobs and verifies the report. The [deployment skill](../skills/agent-deployment/SKILL.md) covers [factory roles and reviewed workers](SOFTWARE_FACTORY.md), [sandboxed repository builds](OPENSHELL.md) as well as [local services](AGENT_DEPLOYMENT.md#what-is-implemented). A caller-installed role supplies user instructions. It stays outside the signed device pack.

Use [factory-preflight](../skills/factory-preflight/SKILL.md) to map a goal to a [task](../src/factory/tasks.json). The client can [check sandbox separation](../skills/check-isolation/SKILL.md), [read an approved GitHub issue](../skills/github-issue/SKILL.md), [handle alerts](../skills/incident-intake/SKILL.md), [verify signed changes](../skills/verify-change/SKILL.md) and [track attempts and cleanup](../skills/factory-observability/SKILL.md). The device returns its installed `task_skills` in `factory.discover`. Check actual caller rights before using any skill.

Try this in the [development demo](LEARN.md#1-what-this-os-is).

```sh
target/debug/useless --home "$DEMO/home" do skill.list
target/debug/useless --home "$DEMO/home" do skill.read read-file
```

The catalog below links to the signed skill sources. The running device reads its installed copy. A catalog entry may describe work unavailable to a particular model, guest or profile. The [access rules](POLICY.md#allow-list) take precedence.

[Factory](#run-the-software-factory) · [Conversation](#start-a-conversation) · [Files](#find-and-manage-files) · [Diagnostics](#investigate-the-machine) · [Memory](#remember-and-schedule) · [Desktop](#use-the-desktop-and-network) · [Development](#manage-the-development-environment) · [Companion](#work-with-a-companion)

### Run the software factory

| Skill file | What the guidance covers |
| --- | --- |
| [`repair-project`](../trusted/skills/repair-project/SKILL.md) | Use a device pipeline for a verified change or incident diagnosis |
| [`operate-program`](../trusted/skills/operate-program/SKILL.md) | Coordinate an objective, check rollout evidence and inspect recovery |
| [`build-worker`](../trusted/skills/build-worker/SKILL.md) | Build an approved project or run a private check by reference |
| [`run-sandbox`](../trusted/skills/run-sandbox/SKILL.md) | Run supplied Python in a fresh sandbox |
| [`solve-python`](../trusted/skills/solve-python/SKILL.md) | Generate a worker from a goal with tests and expected output |
| [`inspect-patch`](../trusted/skills/inspect-patch/SKILL.md) | Review verified edits, dependency inventory and evidence limits |
| [`diagnose-factory`](../trusted/skills/diagnose-factory/SKILL.md) | Explain job stages, opt-in feedback and telemetry delays |
| [`check-factory-job`](../trusted/skills/check-factory-job/SKILL.md) | Reconnect, check a private verdict, cancel or recover a job |

### Start a conversation

| Skill file | What the guidance covers |
| --- | --- |
| [`help`](../trusted/skills/help/SKILL.md) | Explains what Useless OS can do in ordinary language |
| [`who-are-you`](../trusted/skills/who-are-you/SKILL.md) | Explains that this device has its own mind |
| [`talk`](../trusted/skills/talk/SKILL.md) | Keep replies short and non-technical |
| [`rules`](../trusted/skills/rules/SKILL.md) | Review the device rules |
| [`denied`](../trusted/skills/denied/SKILL.md) | Explain an action refusal |
| [`cannot-do`](../trusted/skills/cannot-do/SKILL.md) | Explain why the requested operation is unavailable |
| [`missing-job`](../trusted/skills/missing-job/SKILL.md) | Record a missing capability or explain a permitted alternative |
| [`capacity-notice`](../trusted/skills/capacity-notice/SKILL.md) | Explains which features this machine can run |
| [`device-status`](../trusted/skills/device-status/SKILL.md) | Summarizes device health, guests, disk, memory, time, patrol, and frontier readiness |
| [`what-time`](../trusted/skills/what-time/SKILL.md) | Reports the device date and time |

### Find and manage files

| Skill file | What the guidance covers |
| --- | --- |
| [`home`](../trusted/skills/home/SKILL.md) | Returns to the home folder |
| [`where-am-i`](../trusted/skills/where-am-i/SKILL.md) | Reports the current folder |
| [`list-files`](../trusted/skills/list-files/SKILL.md) | Lists files in the current folder |
| [`open-folder`](../trusted/skills/open-folder/SKILL.md) | Opens a named folder |
| [`make-folder`](../trusted/skills/make-folder/SKILL.md) | Creates a folder |
| [`read-file`](../trusted/skills/read-file/SKILL.md) | Reads a file and shows its contents |
| [`write-file`](../trusted/skills/write-file/SKILL.md) | Write a new file. Overwriting from a model request requires approval |
| [`add-to-file`](../trusted/skills/add-to-file/SKILL.md) | Appends text to a file |
| [`file-info`](../trusted/skills/file-info/SKILL.md) | Reports whether a path is a file or folder, its size, and when it changed |
| [`find-file`](../trusted/skills/find-file/SKILL.md) | Finds files by name |
| [`folder-size`](../trusted/skills/folder-size/SKILL.md) | Reports how large a folder is |
| [`copy-file`](../trusted/skills/copy-file/SKILL.md) | Copies a file to a new name |
| [`copy-folder`](../trusted/skills/copy-folder/SKILL.md) | Copies a folder and everything in it |
| [`move-file`](../trusted/skills/move-file/SKILL.md) | Renames or moves a file |
| [`delete-file`](../trusted/skills/delete-file/SKILL.md) | Deletes a named file |
| [`delete-folder`](../trusted/skills/delete-folder/SKILL.md) | Removes an empty folder |
| [`cleanup`](../trusted/skills/cleanup/SKILL.md) | Deletes only the files the user named |
| [`pack-folder`](../trusted/skills/pack-folder/SKILL.md) | Packs a folder into an archive |
| [`unpack-folder`](../trusted/skills/unpack-folder/SKILL.md) | Unpacks an archive into a folder |
| [`backup-workspace`](../trusted/skills/backup-workspace/SKILL.md) | Packs the workspace into a backup archive |

### Investigate the machine

| Skill file | What the guidance covers |
| --- | --- |
| [`connections`](../trusted/skills/connections/SKILL.md) | Reports current network connections |
| [`network-status`](../trusted/skills/network-status/SKILL.md) | Reports whether the device network looks connected |
| [`list-processes`](../trusted/skills/list-processes/SKILL.md) | Inspect active processes and guest records |
| [`what-is-running`](../trusted/skills/what-is-running/SKILL.md) | List owner and guest processes |
| [`list-users`](../trusted/skills/list-users/SKILL.md) | Lists the user accounts on this machine |
| [`service-status`](../trusted/skills/service-status/SKILL.md) | Reports machine services and whether a named service is active |
| [`machine-log`](../trusted/skills/machine-log/SKILL.md) | Shows recent machine log lines |
| [`disk-space`](../trusted/skills/disk-space/SKILL.md) | Reports free disk space |
| [`memory-status`](../trusted/skills/memory-status/SKILL.md) | Reports memory and load |
| [`recent-events`](../trusted/skills/recent-events/SKILL.md) | Shows recent device actions |
| [`connected-devices`](../trusted/skills/connected-devices/SKILL.md) | Shows USB devices, disks, and other hardware that just connected |
| [`patrol-status`](../trusted/skills/patrol-status/SKILL.md) | Reads the latest sentinel patrol of disk, memory, model, guests, and due reminders |

### Remember and schedule

| Skill file | What the guidance covers |
| --- | --- |
| [`notes`](../trusted/skills/notes/SKILL.md) | Keeps and reads user notes |
| [`recall-memory`](../trusted/skills/recall-memory/SKILL.md) | Reads or searches agent memory |
| [`remember-memory`](../trusted/skills/remember-memory/SKILL.md) | Stores agent memory in the device database |
| [`small-world`](../trusted/skills/small-world/SKILL.md) | Explain device facts, reminders, patrol, disks and guests |
| [`recall-world`](../trusted/skills/recall-world/SKILL.md) | Reads or searches durable world facts |
| [`remember-world`](../trusted/skills/remember-world/SKILL.md) | Stores a durable world fact such as a person, place, or preference |
| [`forget-world`](../trusted/skills/forget-world/SKILL.md) | Deletes one durable world fact |
| [`list-reminders`](../trusted/skills/list-reminders/SKILL.md) | Lists reminders the device is keeping |
| [`set-reminder`](../trusted/skills/set-reminder/SKILL.md) | Sets a reminder that the device will notice when it is due |
| [`cancel-reminder`](../trusted/skills/cancel-reminder/SKILL.md) | Cancels one reminder |
| [`calendar`](../trusted/skills/calendar/SKILL.md) | Adds, lists, or cancels calendar events |
| [`send-mail`](../trusted/skills/send-mail/SKILL.md) | Sends and reads device mail, including internet mail |

### Use the desktop and network

| Skill file | What the guidance covers |
| --- | --- |
| [`desktop`](../trusted/skills/desktop/SKILL.md) | Explains desktop jobs such as browsing, camera, pictures, files, sound, clipboard, and screenshots |
| [`browse-web`](../trusted/skills/browse-web/SKILL.md) | Opens a web page on this device and shows it in the viewer |
| [`fetch-url`](../trusted/skills/fetch-url/SKILL.md) | Fetches an http or https page through the body |
| [`download-file`](../trusted/skills/download-file/SKILL.md) | Downloads a file from an http or https URL into the workspace |
| [`save-page`](../trusted/skills/save-page/SKILL.md) | Fetches a web page and saves it to a file |
| [`show-image`](../trusted/skills/show-image/SKILL.md) | Shows a workspace image in the desktop viewer |
| [`take-screenshot`](../trusted/skills/take-screenshot/SKILL.md) | Captures the current screen |
| [`use-camera`](../trusted/skills/use-camera/SKILL.md) | Lists cameras and takes a picture |
| [`list-audio`](../trusted/skills/list-audio/SKILL.md) | Lists speakers and microphones |
| [`play-sound`](../trusted/skills/play-sound/SKILL.md) | Plays a sound file from the workspace |
| [`listen-speech`](../trusted/skills/listen-speech/SKILL.md) | Listens for a short spoken phrase |
| [`speak-aloud`](../trusted/skills/speak-aloud/SKILL.md) | Speaks a short message aloud |
| [`use-clipboard`](../trusted/skills/use-clipboard/SKILL.md) | Reads or writes the device clipboard |
| [`copy-from-disk`](../trusted/skills/copy-from-disk/SKILL.md) | Copies a file or folder from a removable disk into the workspace |
| [`copy-to-disk`](../trusted/skills/copy-to-disk/SKILL.md) | Copies a workspace file or folder onto a removable disk |
| [`join-wifi`](../trusted/skills/join-wifi/SKILL.md) | Lists nearby Wi-Fi networks and joins one |
| [`peer-device`](../trusted/skills/peer-device/SKILL.md) | Finds, adds, lists, or talks to another Useless OS device |

### Manage the development environment

| Skill file | What the guidance covers |
| --- | --- |
| [`caller-auth`](../trusted/skills/caller-auth/SKILL.md) | Explain local enrollment and token management. Use the operator commands |
| [`configure-llm`](../trusted/skills/configure-llm/SKILL.md) | Set a [provider endpoint and model](LLM.md#configure-remote). Use the dedicated key prompt |
| [`configure-claude`](../trusted/skills/configure-claude/SKILL.md) | Legacy skill name for external key setup. Check the configured endpoint |
| [`frontier-status`](../trusted/skills/frontier-status/SKILL.md) | Check whether an enhancement key is configured |
| [`use-frontier`](../trusted/skills/use-frontier/SKILL.md) | Describe optional external assistance under the development policy |
| [`encrypt-vault`](../trusted/skills/encrypt-vault/SKILL.md) | Explain the owner memory lock |
| [`want-package`](../trusted/skills/want-package/SKILL.md) | Find a package and show its source. Follow the local package decision process |
| [`run-code`](../trusted/skills/run-code/SKILL.md) | Route coding requests to sandbox jobs and explain direct host execution |
| [`run-script`](../trusted/skills/run-script/SKILL.md) | Explain local operator scripts. Model requests cannot execute them |
| [`build-agent`](../trusted/skills/build-agent/SKILL.md) | Plan a role or worker, or request a guest under policy |
| [`list-agents`](../trusted/skills/list-agents/SKILL.md) | Lists guest agents and their jobs |
| [`ask-agent`](../trusted/skills/ask-agent/SKILL.md) | Sends work to a named guest agent |
| [`stop-agent`](../trusted/skills/stop-agent/SKILL.md) | Stops a guest agent |
| [`watch-world`](../trusted/skills/watch-world/SKILL.md) | Names a guest as the world watcher, or reads what the watcher has seen |

### Work with a companion

| Skill file | What the guidance covers |
| --- | --- |
| [`flipper-status`](../trusted/skills/flipper-status/SKILL.md) | Finds an attached Flipper Zero and reports its USB, Bluetooth, firmware, and power state |
| [`flipper-files`](../trusted/skills/flipper-files/SKILL.md) | Lists files on an attached Flipper Zero SD card |
| [`flipper-console`](../trusted/skills/flipper-console/SKILL.md) | Shows a short prompt on the Flipper remote console and reads the last reply or button |
| [`flipper-gpio`](../trusted/skills/flipper-gpio/SKILL.md) | Reads or sets a Flipper Zero GPIO pin |
| [`flipper-hid`](../trusted/skills/flipper-hid/SKILL.md) | Explain the companion's USB HID path and hardware limitations |
| [`flipper-ir`](../trusted/skills/flipper-ir/SKILL.md) | Receives or sends infrared with an attached Flipper Zero |
| [`flipper-nfc`](../trusted/skills/flipper-nfc/SKILL.md) | Read a tag or present a stored NFC file |
| [`flipper-subghz`](../trusted/skills/flipper-subghz/SKILL.md) | Receives or sends Sub-GHz radio with an attached Flipper Zero |

## Maintaining the catalog

Each directory contains `SKILL.md` with a matching `name` and a `description` in its frontmatter. The [loader](../src/skills.rs) validates the pack. Supporting files, including any `check.json` companion, also enter the signed bytes. Review changes to those files as runtime changes. Follow the [signing guide](TRUSTED_SOURCE.md) before testing an updated pack.

After adding or renaming a skill, check the table against the folders using the [documentation checks](TEST.md#documentation-checks).
