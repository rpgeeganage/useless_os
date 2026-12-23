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
8. Everyday file jobs are body actions: write, append, delete, copy, move, make folder, find, stat, pack, unpack.
9. Linux facts the Debian image already exposes become typed body actions first, then Agent Skills: time, health, disk, network, processes, services, connections, users, machine log, and recent events.
9a. An attached Flipper Zero is a companion device. The body owns USB and Bluetooth discovery and typed Flipper actions. The Flipper does not boot Debian or the 4B mind.
9b. The owner watches USB, removable disks, network links, and Flipper attach or detach. The open console asks whether to show a newly connected device. The body does not parse the answer.
9c. Release builds ARM64 EFI, x86_64 EFI, and Raspberry Pi images on split native runners.
10. The machine underneath stays a normal Debian OS. User requests stay in user land. A package request searches the Debian archive, shows the trusted download source, and installs only after the user agrees.
11. Frontier setup happens in the terminal. The body captures the API key. The key never enters model context.
12. Local Qwen stays the main mind. Frontier setup stores a key and does not replace the local model. The local mind may request `mind.enhance` for hard work. Trivial work stays on the local mind.
13. Host tests use the stub driver as a stand-in agent.
14. Docker remains the local test vehicle. A release tag builds the ARM64 ISO, x86_64 ISO, Pi image, and changelog.
15. A free agent harness is not the OS.
16. Guest agents are natural-language programs owned by the body. Each guest has a name, a job, a folder, reduced policy, and durable history.
17. Guests cannot build other agents, store secrets, enhance with frontier, read the device log, search or install packages, or change policy. The owner can tell a guest to work and can kill it.
18. One model runs at a time. Guest turns share the device mind through a body lock.
19. The web console talks to the same owning agent. The page uses a Codex-style terminal layout. ttyd, gotty, wetty, and just-bash are not used, because they expose or emulate a shell.
20. Boot marks the device ready. `useless owner` is the resident mind. Surfaces attach to that owner on localhost.
21. Full conversation history lives on disk. The model sees a trimmed working set.
22. Outer rails wrap the owner: one turn at a time, turn timeout, observation cap, stale lock recovery, and guest pid identity.
23. After start, the owner writes the self-model and revives guests that were alive before a restart.

## Build order

1. Resident owner, queue, durable history, and surface clients.
2. History trim, observation cap, and a larger reply budget.
3. Resident `llama-server` when the signed driver is `llama.cpp`.
4. Outer rails around the owner.
5. Linux capability slice and matching skills.
6. Guest memory and revive.
7. Living self-model.
8. Web console as a Codex-style terminal and owner-backed surface.
9. Docs, host tests, secondary verification, commit, and push. No release tag.

## Status

| Item | State |
|---|---|
| Agent console as user prompt | Done |
| Signed skills and catalog | Done. 56 Agent Skills folders |
| Device events and console banner | Done for the host stub path. Stub USB notice, CLI/web ASCII art, and bigger-LLM notice |
| Flipper companion | Done for stub and host path. No Flipper was attached, so live USB/HID hardware is unverified |
| Everyday body actions | Done |
| Linux capability slice | Done. Processes, services, connections, users, and machine log |
| Resident owner | Done. Console, web, and `intend` attach to one owner with durable history |
| History trim and observation cap | Done |
| Resident llama-server | Coded. Docker image rebuild in progress |
| Outer rails | Done for turn queue, timeout, stale lock recovery, and guest pid identity |
| Guest memory and revive | Done |
| Living self-model | Done. Boot and owner turns write self.json |
| Web console | Codex-style terminal layout with a sidebar, transcript, and `›` prompt |
| Tests | `cargo test`: 10 unit tests, 39 runtime integration tests, and 1 web console test passed |
| Host smoke | Passed. 47 skills, proc.list, user.list, and two intend turns shared owner history |
| Docker image | Rebuilt with `llama-server`. `user.list` returned Debian users. 47 skills are in the image |
| Docker local-model smoke | Passed. `intend "what can you do"` started the owner and answered in ordinary language |
| Web console | Codex-style terminal served. Stub turns `what time is it` and `mobile check` returned `stub heard: ...`. Reload kept owner history. Desktop sidebar and mobile transcript both worked |
| Secondary verification | Flipper runtime claims passed. Guest-denial doc gaps in CLI.md, LIMITS.md, TEST.md, and STATE.md were then corrected |
| Release workflow | Push to `main` only. No new release tag |
| ISO and VM disk | Earlier images exist. This cut still needs a VM boot check. Live `mind.enhance` still needs a frontier key |

## Next concrete step

Connect a real Flipper on USB, confirm `flipper.list` finds it, and send `flipper.status`. Then boot the x86_64 ISO in a VM and run `wget` console smoke with `yes`. After that, rebuild the Docker image so the web console and Flipper skills are in the runtime. Live `mind.enhance` still needs a frontier key. Do not create a release tag unless asked.
