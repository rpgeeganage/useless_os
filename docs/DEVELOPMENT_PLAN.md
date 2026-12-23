# Development plan

This plan is the working contract for the current Useless OS working tree. Update it as the build proceeds. Record actual outcomes, including failed or unrun checks. The published tag `v0.0.3` is a different cut. Release status is HOLD in [Release readiness](RELEASE_READINESS.md).

## Goal

Finish a device with its own mind. The first useful job for this working tree is a bench investigation: an agent asks why a test failed and retrieves a report backed by the log. Bench and development profiles stay separate.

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
9d. Desktop jobs stay typed body actions. The web console shows pages, the camera, files, and pictures in a viewer. `browse.open` renders the page on this device with headless Chromium or Chrome and streams that frame to the web viewer. It does not open the operator desktop browser. Site names such as `google` become `https` addresses. The user still talks in ordinary language. There is no interactive user shell and no full window manager.
10. The machine underneath stays a normal Debian OS. User requests stay in user land. A package request searches the Debian archive, shows the trusted download source, and installs only after the user agrees.
11. Frontier setup happens in the terminal. The body captures the API key. The key never enters model context.
12. Local Qwen stays the main mind. Frontier setup stores a key and does not replace the local model. The local mind may request `mind.enhance` for hard work. Trivial work stays on the local mind.
13. Host tests use the stub driver as a stand-in agent.
14. Docker remains the local test vehicle. A release tag builds the ARM64 ISO, x86_64 ISO, Pi image, and changelog.
15. Rig runs the mind loop for `llama.cpp` and `openai`. The body, policy, and typed actions remain the OS. Host tests keep the stub JSON loop.
16. Guest agents are natural-language programs owned by the body. Each guest has a name, a job, a folder, reduced policy, and durable history.
17. Guests cannot build other agents, store secrets, enhance with frontier, read the device log, search or install packages, or change policy. The owner can tell a guest to work and can kill it.
18. One model runs at a time. Guest turns share the device mind through a body lock.
19. The web console talks to the same owning agent. Talk is the home surface. Desktop, Files, Features, Agents, and Device live in tabs. On a wide screen Talk stays visible and tools open beside it. ttyd, gotty, wetty, and just-bash are not used, because they expose or emulate a shell.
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
| Essential | Always | Files, skills, health, disk, network facts, world memory, SQLite memory, reminders, patrol, packages, capacity notice, caller authentication, console, A2A, ACP, A2C |
| Good to have | Compact or full: at least 2 GiB RAM | Browse, download, camera, screenshot, sound, clipboard, removable disks, backup, guests, calendar, mail, Wi-Fi, user-land scripts, user-land Python 3 and JavaScript |
| Nice to have | Full: at least 6 GiB RAM and 2 CPUs | Speech listen and speak, vault encryption, peer devices, frontier enhancement |

Caller authentication stays on every rank. A public web listener requires it. The web Features panel lists every catalog name as on or off. The web Agents panel shows the A2A, ACP, and A2C doors and can issue or revoke a caller token.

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
8. Web console as a Talk-first tabbed owner surface.
9. Desktop jobs, device events, and the Flipper companion.
10. Rig mind loop, native llama-server tools, folder copy, file download, and device-rendered browse.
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
23. Human web Features and Agents panels, plus caller-token issue and revoke from the page.
24. Talk-first web tabs, with a wide split so the chat stays on screen.
25. Wi-Fi and SMTP can be set from ordinary chat. The body captures the secret. Another agent configures the same jobs on A2C. Humans stay second.
26. Remote A2A and ACP callers ask the owning mind under the guest subset minus `script.run`. A2C keeps the Wi-Fi and SMTP config extras. Tasks and ACP sessions belong to the creating caller. `peer.login` stores a named caller token.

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
| Later world jobs | Done. Internet mail setup works. Live SMTP send was not run: no mail host or password was available. Live speech listen transcribed with whisper.cpp. Host Wi-Fi list worked again on 23 Dec 2026 and named preferred networks. A missing network join was refused. This Mac was still not associated with Wi-Fi, so a real join was not run. Two local web peers answered ping, status, and tell |
| Tests | 23 unit, 54 runtime, 8 web. The web tests cover `/api/features`, `/api/agents`, caller issue, caller revoke, the Talk-first tabs, A2C Wi-Fi/SMTP config, `/api/secret`, a stub device browse frame, caller-scoped A2A and ACP, stdio ACP, and named peer login |
| Native agent doors | Done. Host web tests cover the public A2A card, an A2A stub turn, ACP initialize/session/prompt, A2C handshake plus typed `time.read`, a per-caller token, and public-listen authentication. `shell` and `script.run` are refused |
| Caller tokens and LAN discovery | Done. `caller.add` issues a token. Public web listen requires auth. `peer.scan` found a live LAN beacon on this Mac. `peer.tell` used A2A and returned the stub reply |
| Web Features and Agents panels | Done. Features lists 34 capacity names as on or off. Agents shows the A2A, ACP, and A2C doors. The page issued `night-agent`, the token called A2A, and clicking `desk-agent` revoked that token. Browse opened `https://example.com`. Camera showed a stub frame |
| Talk-first web tabs | Done. The page opens on Talk with the `>` prompt. Wide layout keeps Talk beside Desktop, Files, Features, Agents, and Device. Reload stayed on Talk even with a leftover browse or camera view. Features showed `full · 34/34`. Agents issued and revoked `tab-check-agent`. A stub turn answered from Talk. Desktop Browse opened `https://example.com`. Camera showed a stub frame. A 390px window hid Talk on tool tabs and restored the prompt on Talk |
| Chat and A2C Wi-Fi/SMTP config | Done. Chat `secret.ask` waits for the console or Talk form. A2C exposes `wifi.list`, `wifi.join`, `wifi.status`, `mail.setup`, `mail.status`, `secret.store`, and `secret.status`. Host stub cannot prove Qwen skill use. Talk showed the SMTP password form, stored the value, and hid the form. A2C stored Wi-Fi and SMTP secrets without echoing them, joined stub `home-net`, and sent mail through a local SMTP sink. Live public SMTP and a real Wi-Fi join were not run |
| Principal-engineer host check | 23 Dec 2026. `cargo test` passed: 22 unit, 53 runtime, 5 web. `skill.list` printed 92 lines. Host `wifi.list` named preferred networks. A missing SSID was refused. Stub join worked. A2C configured Wi-Fi and SMTP and refused `script.run`. A local SMTP sink received both a body send and an A2C send. Secrets did not appear in audit or replies. Talk captured an SMTP password. Public listen and the UI home still required caller authentication. Live public SMTP, a real Wi-Fi join, and Qwen skill use were not run |
| Device-side browse stream | Done. `browse.open` and Desktop Open render with headless Chrome on this Mac, write `workspace/browse/live.png`, and stream `/api/browse/frame` into the Desktop viewer. `https://example.com` showed Example Domain in that viewer. Camera stub, Files `browse/live.png`, Talk, and reload-on-Talk still worked. Host tests: 22 unit, 53 runtime, 5 web |
| Live Qwen | Host Qwen answered `what can you do` and wrote plus ran `hi.py`. The rebuilt ARM64 ISO answered the same question in owner history, then a warm A2A `what time is it` completed in about 76 seconds |
| Docker image | Rebuilt on this Mac for this cut, including the A2A, ACP, and A2C doors |
| Flipper hardware | Not attached. `flipper.list` said the device is not initialized |
| Vault encryption boot | Host vault enable, reboot, and memory restore worked. ISO and Pi encryption boot were not run |
| ISO / Pi | ARM64 ISO and VM disk rebuilt earlier on 23 Dec 2026. QEMU booted that ISO: kernel, systemd, web hello, A2A card, A2C `time.read` and `health.read`. That boot used the image from before public-listen authentication. This later source was not rebuilt into a local ISO because disk was tight. Pi image was not rebuilt. x86 ISO was not rebuilt |
| `v0.0.3` images | Published. Run `51371892991` succeeded for changelog, ARM64, x86_64, Pi, and publish. Those images are the tagged native-door cut. They do not include the later Features and Agents panels, Talk-first tabs, Wi-Fi/SMTP chat and A2C config, or device-side browse stream |
| Documentation overhaul | Updated for mail, peers, code jail, 92 skills, A2A/ACP/A2C, caller tokens, public-listen authentication, LAN discovery, the 900 second owner timeout, `secret.ask smtp`, the fact that first boot has no factory passphrase, the web Features and Agents panels, and the Talk-first tabs. Cold start is `docs/LEARN.md`. The skill catalog is `docs/SKILLS.md`. Live SMTP, a real Wi-Fi join, and ISO/Pi boot are documented as live checks |
| Remote rights and docs | Done. A2A and ACP use the remote mind list, including across the owner process and the Rig tool thread. A remote mind cannot run `script.run`, `wifi.join`, or `pkg.install`. Local `do` and `intend` still can. Tasks and ACP sessions are caller-scoped. Unknown ACP sessions are refused. `peer.login` stored a named caller token on a second local web server, and `peer.tell` returned the stub reply. Host tests: 23 unit, 54 runtime, 8 web. The web console served `/logo.svg`. Talk answered `what can you do`. Features showed `full · 34/34`. Agents listed A2A, ACP, and A2C. README, logo, and `docs/INDEX.md` are the documentation front. Live public SMTP, a real Wi-Fi join, Qwen ordinary-language jobs, and ISO or Pi boot were not run |

## Current verification

| Date | Revision | Device | Method | Result |
|---|---|---|---|---|
| 2026-12-23 | `a6982d3` dirty | this Mac | `cargo test --locked --no-fail-fast` | PASS. 83 unit, 101 runtime, 29 web |
| 2026-12-23 | `5a4aa15` dirty | this Mac | `cargo fmt --all -- --check` | PASS |
| 2026-12-23 | `5a4aa15` dirty | this Mac | `cargo clippy --locked --all-targets -- -D warnings` | PASS |
| 2026-12-23 | `5a4aa15` dirty | this Mac | Python bench and manifest tests | PASS. 35 bench tests, 6 manifest tests |
| 2026-12-23 | `5a4aa15` dirty | hosted CI | check workflow | UNRUN |
| 2026-12-23 | `5a4aa15` dirty | Qwen appliance | live bench investigation | UNRUN |
| 2026-12-23 | `5a4aa15` dirty | Pi / x86 | boot | UNRUN |

## Next concrete step

Run hosted CI on this revision. Live Qwen, a signed bench image, device boot, independent review, and the five-developer pilot remain UNRUN. Do not tag or declare a supported release while [Release readiness](RELEASE_READINESS.md) is HOLD.
