# Development plan

This plan is the working contract for the current Useless OS cut. Update it as the build proceeds. Record actual outcomes, including failed or unrun checks.

## Goal

Finish the first Useless OS cut: a device with its own mind, and a small civilization of agents on top of it.

The operator talks in ordinary language. The body does not parse that language. The owning agent reads trusted skills, asks the body for gated actions, and answers the user. A user can say "build this agent" and the owning mind creates a guest agent with a job. The body owns every guest and can kill it.

The machine underneath stays a normal Debian OS. User requirements are handled in user land.

The owning agent is a resident process. Console, web, and `intend` are surfaces of that owner. The local model stays loaded. History survives a closed page and a restarted console.

## Design decisions

1. Console lines except `quit` and `exit` are user prompts to the agent.
2. The body does not map phrases to actions or skills. The stub test driver also does not map phrases.
3. Skills load only from the signed trusted source and the vault.
4. Skills follow the Agent Skills standard: `skills/<name>/SKILL.md` with `name` and `description` frontmatter.
5. The agent sees a skill catalog, then loads one skill with `skill.read`. Frontier enhancement receives the same catalog.
6. A skill is advice. Policy and the gate remain authority.
7. Kernel work stays typed body actions. MCP is out of this cut.
8. Everyday file jobs are body actions: write, append, delete, copy, move, make folder, copy folder, find, stat, pack, unpack, and download.
9. Linux facts the Debian image already exposes become typed body actions first, then Agent Skills: time, health, disk, network, processes, services, connections, users, machine log, and recent events.
9a. An attached Flipper Zero is a companion device. The body owns USB and Bluetooth discovery and typed Flipper actions. The Flipper does not boot Debian or the 4B mind.
9b. The owner watches USB, removable disks, network links, and Flipper attach or detach. The open console asks whether to show a newly connected device. The body does not parse the answer.
9c. Release builds ARM64 EFI, x86_64 EFI, and Raspberry Pi images on split native runners.
9d. Desktop jobs stay typed body actions. The web console shows pages, the camera, files, and pictures in a viewer. `browse.open` also opens a real browser when the machine can show one. Site names such as `google` become `https` addresses. The user still talks in ordinary language. There is no shell and no full window manager.
10. The machine underneath stays a normal Debian OS. User requests stay in user land. A package request searches the Debian archive, shows the trusted download source, and installs only after the user agrees.
11. Frontier setup happens in the terminal. The body captures the API key. The key never enters model context.
12. Local Qwen stays the main mind. Frontier setup stores a key and does not replace the local model. The local mind may request `mind.enhance` for hard work. Trivial work stays on the local mind.
13. Host tests use the stub driver as a stand-in agent.
14. Docker remains the local test vehicle. A release tag builds the ARM64 ISO, x86_64 ISO, Pi image, and changelog.
15. Rig runs the mind loop for `llama.cpp` and `openai`. The body, policy, and typed actions remain the OS. Host tests keep the stub JSON loop.
16. Guest agents are natural-language programs owned by the body. Each guest has a name, a job, a folder, reduced policy, and durable history.
17. Guests cannot build other agents, store secrets, enhance with frontier, read the device log, search or install packages, or change policy. The owner can tell a guest to work and can kill it.
18. One model runs at a time. Guest turns share the device mind through a body lock.
19. The web console talks to the same owning agent. The page uses a Codex-style terminal layout. ttyd, gotty, wetty, and just-bash are not used, because they expose or emulate a shell.
20. Boot marks the device ready. `useless owner` is the resident mind. Surfaces attach to that owner on localhost.
21. Full conversation history lives on disk. The model sees a trimmed working set.
22. Outer rails wrap the owner: one turn at a time, turn timeout, observation cap, stale lock recovery, and guest pid identity.
23. After start, the owner writes the self-model and revives guests that were alive before a restart.
24. The owner is a sentinel. It patrols disk, memory, the local model, guests, and due reminders, and writes notices into the device event stream. Patrol does not take the model lock.
25. The device keeps a small world: durable facts, reminders, missing-job gaps, a workspace backup, removable-disk copy, clipboard, sound play, and a named watch guest. There is still no shell.

## Build order

1. Resident owner, queue, durable history, and surface clients.
2. History trim, observation cap, and a larger reply budget.
3. Resident `llama-server` when the signed driver is `llama.cpp`.
4. Outer rails around the owner.
5. Linux capability slice and matching skills.
6. Guest memory and revive.
7. Living self-model.
8. Web console as a Codex-style terminal and owner-backed surface.
9. Desktop jobs, device events, and the Flipper companion.
10. Rig mind loop, native llama-server tools, folder copy, file download, and real-browser browse.
11. Non-commercial license. Owner keeps all rights.
12. Docs, host tests, secondary verification, commit, push, and `v0.0.2`.
13. Sentinel world: patrol, world memory, reminders, gaps, removable disks, clipboard, sound play, backup, watch guest, and the web world map.

## Status

| Item | State |
|---|---|
| Agent console as user prompt | Done |
| Signed skills and catalog | Done. 79 Agent Skills folders |
| Desktop jobs | Done for typed actions and the web viewer. Host stub camera, `browse.open` of `https://example.com` and `google`, `audio.list`, and CLI text output passed. Live webcam without `camera.stub`, a real screenshot, and Qwen ordinary-language desktop turns were not run |
| Device events and console banner | Done. CLI and web print the ASCII banner, the bigger-LLM notice, and the connected-device notice |
| Flipper companion | Done for stub and host path. This cut found no extra uncommitted Flipper patch beyond the companion already on `main`. No Flipper was attached, so live USB/HID hardware is unverified |
| Everyday body actions | Done, including `dir.copy` and `file.download` |
| Rig mind loop | Coded for `llama.cpp` and `openai`. Host tests still use the stub JSON loop. Live Qwen tool calling was not run on this Mac |
| Native llama-server tools | `llama-server` starts with `--jinja`. Live tool calls against Qwen were not run |
| Linux capability slice | Done. Processes, services, connections, users, and machine log |
| Resident owner | Done. Console, web, and `intend` attach to one owner with durable history |
| History trim and observation cap | Done |
| Resident llama-server | Coded. Images from earlier cuts are stale until the `v0.0.2` workflow rebuilds them |
| Outer rails | Done for turn queue, timeout, stale lock recovery, and guest pid identity |
| Guest memory and revive | Done |
| Living self-model | Done. Boot and owner turns write self.json |
| Web console | Codex-style terminal with banner, bigger-LLM notice, live device events, script-capable viewer, stub camera, and chat. Host smoke opened Example Domain and Google in the viewer |
| Sentinel world | Done for typed actions, 15 new skills, owner patrol, guest world memory, and the web world map. Host stub smoke passed for world facts, reminders, patrol, removable-disk copy, clipboard, sound play, backup, and gaps. Live Qwen ordinary-language sentinel turns were not run |
| Tests | `cargo test`: 16 unit tests, 48 runtime integration tests, and 1 web console test passed |
| Host smoke | Passed. 79 skills. World write/find, reminder set/list, patrol, stub disk copy, clipboard, sound stub, workspace backup, and gap record |
| Docker image | Not rebuilt on this Mac in this cut. The release workflow rebuilds ARM64, x86_64, and Pi images |
| Docker local-model smoke | Not rerun in this cut |
| License | Non-commercial. Ruwan Geeganage keeps all rights |
| Secondary verification | Passed. Independent check reran `cargo test`, 79-skill smoke, world memory, reminders, patrol, stub disk copy, clipboard, sound stub, backup, gaps, guest world memory, and guest patrol/disk denial. Docker, live Qwen tools, ISO boot, real clipboard hardware, and real USB disks were not run |
| Release workflow | Run `51311561592` failed the x86_64 ISO with about 2.1 GiB free. Rebuild `51321235071` built ARM64, x86_64, and Pi images. Publish then failed while downloading the Pi artifact after the ARM64 and x86_64 artifacts were already on the runner. The tag publish job now uploads one image family at a time, and `Publish release artifacts` can publish a finished run |
| ISO, VM disk, and Pi image | Rebuild `51321235071` produced x86_64 ISO `2.9G`, x86_64 VM disk `4.7G`, ARM64 ISO `3.3G`, ARM64 VM disk `5.3G`, and Pi image `5.7G`. The GitHub release was not created on that run |

## Next concrete step

Publish `v0.0.2` from the successful rebuild artifacts, then boot the x86_64 ISO in a VM and the Pi image on a Pi. Connect a real camera and a real Flipper. Run a Qwen ordinary-language turn that uses native tools, including a reminder or world-memory job. Live `mind.enhance` still needs a frontier key. Commit and push this sentinel cut when asked.
