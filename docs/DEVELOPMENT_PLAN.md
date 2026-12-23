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
9d. Desktop jobs stay typed body actions. The web console shows pages, the camera, files, and pictures in a viewer. `browse.open` also opens a real browser when the machine can show one. Site names such as `google` become `https` addresses. The user still talks in ordinary language. There is no interactive user shell and no full window manager.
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
25. The device keeps a small world: durable facts, reminders, missing-job gaps, a workspace backup, removable-disk copy, clipboard, sound play, and a named watch guest.
26. User-land scripts are a typed `script.run` action. The console still does not become a shell. The mind may write a workspace script and ask the body to run it.
27. Agent memory lives in SQLite. Owner and each guest have a database. JSON world files remain a readable mirror.
28. Boot ranks features as essential, good to have, and nice to have. If RAM, CPU, or disk is short, later ranks stay off and the console tells the user which features are limited.
29. Later world jobs in this cut: local and internet mail, a calendar, speech, Wi-Fi join, vault encryption, caller authentication, and peer devices that can be listed, logged into, checked, and told to work.
30. Missing jobs can be built in user land with Python 3 or JavaScript. `code.write` and `code.run` stay in the workspace. The jail blocks system writes. Only those two languages run on that path.

## Feature ranks

| Rank | When it stays on | Features |
|---|---|---|
| Essential | Always | Files, skills, health, disk, network facts, world memory, SQLite memory, reminders, patrol, packages, capacity notice |
| Good to have | Compact or full: at least 2 GiB RAM | Browse, download, camera, screenshot, sound, clipboard, removable disks, backup, guests, calendar, mail, Wi-Fi, user-land scripts, user-land Python 3 and JavaScript |
| Nice to have | Full: at least 6 GiB RAM and 2 CPUs | Speech listen and speak, vault encryption, peer devices, frontier enhancement |

Caller authentication stays on every rank. A public web listener requires it.

If free disk is under 256 MiB, backup, download, and speech recording stay off even on a full machine.

Host tests and this Mac stay on the full rank unless `capacity.stub` forces a smaller machine.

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
14. Capacity ranks and boot notices.
15. SQLite agent memory.
16. Unconfined user-land `script.run`.
17. Mail, calendar, speech, Wi-Fi, encryption, authentication, and peers.
18. Host tests, secondary verification, docs.
19. Documentation overhaul: diagrams, operator guide, and drift fixes.
20. Internet mail, live speech recognition, Wi-Fi on Docker and ISO, peer control, live later-world checks, and jailed Python 3 and JavaScript.
21. Native agent doors: A2A for other agents, ACP for an editor or client, and A2C for typed body actions.
22. Per-caller tokens, public-listen authentication, LAN discovery, and A2A `peer.tell`.

## Status

| Item | State |
|---|---|
| Agent console as user prompt | Done |
| Signed skills and catalog | Done. 92 Agent Skills folders |
| Desktop jobs | Done. Live camera snap succeeded on this Mac after listing every camera and falling back when the first device hung |
| Sentinel world | Done and pushed as `9d8118f` |
| Capacity ranks | Done. Survival stub limits scripts and prints the capacity notice |
| SQLite agent memory | Done. Owner `mind/agent.db` and guest `agents/<name>/agent.db` |
| User-land scripts | Done. `script.run` runs `/bin/sh`. Console stays a prompt |
| User-land code | Done. `code.write` and `code.run` accept `.py` and `.js`. A write outside the workspace is refused |
| Later world jobs | Done. Internet mail setup works. Live SMTP send was not run. Live speech listen transcribed with whisper.cpp. Host Wi-Fi list worked on 23 Dec 2026 and named preferred networks. A missing network join was refused. This Mac was not associated with Wi-Fi, so a real join was not run. Two local web peers answered ping, status, and tell |
| Tests | 21 unit, 50 runtime, 4 web |
| Native agent doors | Done. Host web tests cover the public A2A card, an A2A stub turn, ACP initialize/session/prompt, A2C handshake plus typed `time.read`, a per-caller token, and public-listen authentication. `shell` and `script.run` are refused |
| Caller tokens and LAN discovery | Done. `caller.add` issues a token. Public web listen requires auth. `peer.scan` found a live LAN beacon on this Mac. `peer.tell` used A2A and returned the stub reply |
| Principal-engineer host check | 23 Dec 2026. `cargo test` passed. `skill.list` printed 92 lines. Localhost hello stayed open. Public listen returned 401 until authentication. A2C handshake was `0.2.0` with no `shell` or `script.run`. ACP stdio initialized a session. A caller token wrote `mind/callers/desk-agent/history.jsonl`. Survival capacity still allowed `auth.enable` and `caller.add` |
| Live Qwen | Host Qwen answered `what can you do` and wrote plus ran `hi.py`. The rebuilt ARM64 ISO answered the same question in owner history, then a warm A2A `what time is it` completed in about 76 seconds |
| Docker image | Rebuilt on this Mac for this cut, including the A2A, ACP, and A2C doors |
| Flipper hardware | Not attached. `flipper.list` returned `[]` |
| Vault encryption boot | Host vault enable, reboot, and memory restore worked. ISO and Pi encryption boot were not run |
| ISO / Pi | ARM64 ISO and VM disk rebuilt earlier on 23 Dec 2026. QEMU booted that ISO: kernel, systemd, web hello, A2A card, A2C `time.read` and `health.read`. That boot used the image from before public-listen authentication. This later source was not rebuilt into a local ISO because disk was tight. Pi image was not rebuilt. x86 ISO was not rebuilt |
| `v0.0.2` images | This cut is not in that release. `v0.0.3` is the release for this cut |
| Documentation overhaul | Updated for mail, peers, code jail, 92 skills, A2A/ACP/A2C, caller tokens, public-listen authentication, LAN discovery, the 900 second owner timeout, `secret.ask smtp`, and the fact that first boot has no factory passphrase. Cold start is `docs/LEARN.md`. The skill catalog is `docs/SKILLS.md`. Live SMTP, a real Wi-Fi join, and ISO/Pi boot are documented as live checks |

## Next concrete step

Publish `v0.0.3` from this cut. After the release images exist, boot the new ARM64 ISO and confirm public-listen authentication. Rebuild is not required on this Mac. Run live SMTP when a real mail host and password are available. Join a real Wi-Fi network only with a network this machine may use. Boot the Pi image on a Pi 4 or Pi 5. Try vault encryption on a persistent VM disk. Attach a Flipper if a hardware check is needed.
