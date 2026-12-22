# Development plan

This plan is the working contract for the current Useless OS cut. Update it as the build proceeds. Record actual outcomes, including failed or unrun checks.

## Goal

Finish the first Useless OS cut: a device with its own mind, and a small civilization of agents on top of it.

The operator talks in ordinary language. The body does not parse that language. The owning agent reads trusted skills, asks the body for gated actions, and answers the user. A user can say "build this agent" and the owning mind creates a guest agent with a job. The body owns every guest and can kill it.

The machine underneath stays a normal Debian OS. User requirements are handled in user land.

## Design decisions

1. Console lines except `quit` and `exit` are user prompts to the agent.
2. The body does not map phrases to actions or skills. The stub test driver also does not map phrases.
3. Skills load only from the signed trusted source and the vault.
4. Skills follow the Agent Skills standard: `skills/<name>/SKILL.md` with `name` and `description` frontmatter.
5. The agent sees a skill catalog, then loads one skill with `skill.read`. Frontier enhancement receives the same catalog.
6. A skill is advice. Policy and the gate remain authority.
7. Kernel work stays typed body actions. MCP is out of this cut.
8. Everyday file jobs are body actions: write, append, delete, copy, move, make folder, find, stat, pack, unpack.
9. Linux facts the Debian image already exposes become typed body actions first, then Agent Skills: time, health, disk, network, processes, and recent events.
10. The machine underneath stays a normal Debian OS. User requests stay in user land. A package request searches the Debian archive, shows the trusted download source, and installs only after the user agrees.
11. Frontier setup happens in the terminal. The body captures the API key. The key never enters model context.
12. Local Qwen stays the main mind. Frontier setup stores a key and does not replace the local model. The local mind may request `mind.enhance` for hard work. Trivial work stays on the local mind.
13. Host tests use the stub driver as a stand-in agent.
14. Docker remains the local test vehicle. A release tag builds the bootable ISO and writes the changelog.
15. A free agent harness is not the OS.
16. Guest agents are natural-language programs owned by the body. Each guest has a name, a job, a folder, and a reduced policy.
17. Guests cannot build other agents, store secrets, enhance with frontier, read the device log, search or install packages, or change policy. The owner can tell a guest to work and can kill it.
18. One model runs at a time. Guest turns share the device mind through a body lock.
19. The web console talks to the same owning agent. xterm.js draws a terminal view. ttyd, gotty, and wetty are not used, because they expose a PTY and look like a shell.

## Status

| Item | State |
|---|---|
| Agent console as user prompt | Done |
| Signed skills and catalog | Done. 42 Agent Skills folders, each with `SKILL.md` |
| Everyday body actions | Done |
| Linux health jobs | Done. Time, health, disk, network, processes, recent events, file stat, pack, unpack |
| Skill pack for every user job | Done. Official `skills-ref validate` passed for all 42 skills |
| Debian package search and install | Done. Body uses apt, shows Debian sources, and installs only from a trusted archive after the user agrees |
| Hidden frontier secret setup | Done. Enhancement only, local mind stays signed |
| Guest agent civilization | Done. Build, tell, list, kill |
| Phrase maps in stub | Removed |
| Tests | `cargo test`: 4 unit tests, 31 runtime integration tests, and 1 web console test passed |
| Docs | Refreshed for Linux jobs, packages, user-land handling, local tests, and Docker publish. LLM runtime numbers, guest policy, package failures, and the architecture action path now match the code |
| Host smoke | Passed. `skill.list` returned 42 catalog lines. `pkg.search curl` said the package manager is not available. `pkg.search 'curl;id'` was rejected as an invalid name. Linux typed actions returned JSON. Pack and unpack worked |
| Docker rebuild | Done. Image contains 42 `SKILL.md` files |
| Docker typed smoke | Passed. `health.read`, `net.status`, `disk.read`, `proc.list`, and `time.read` returned Debian facts. `pkg.search curl` was trusted and already installed from `deb.debian.org`. `pkg.search wget` showed `http://deb.debian.org/debian/pool/main/w/wget/wget_1.25.0-2_arm64.deb`. `pkg.install wget` installed from that URI. An unknown package was not downloaded |
| Docker local-model smoke | Passed for `intend "I want wget"`. Console follow-up `yes` reached the mind. `pkg.install` was requested without a package name and denied. wget was not installed. The agent loop now asks for the package name in `target` after that denial |
| Release workflow | Added. A version tag builds the ARM64 ISO and VM disk, writes the changelog, and publishes a GitHub release |
| ISO and VM disk | Built locally. `useless-os-arm64.iso` is 2.8G and reports as bootable ISO 9660. `useless-os-arm64.img` is 8.0G with GRUB EFI installed. QEMU boot was not run on this Mac |
| Web console | Added. Host stub UI served Talk and Console views. A submitted line returned `stub heard: ...` |
| Secondary validation | Passed the typed contract: host apt unavailable, guest subset omits package actions, Docker `pkg.search curl` trusted from Debian. That pass saw 4 unit and 29 integration tests. This cut then added the skill-name denial test and the NL wget smoke |
| Earlier Docker local-model smoke | Earlier image: `intend "what can you do"` and `intend "goto my home folder"` answered in ordinary language |

## Next concrete step

Commit, push, and tag `v0.0.1` when asked. Retest the wget `yes` install with the package-name hint, run live `mind.enhance` when a frontier key is available, boot the ISO in a VM, and smoke the Docker web console with Qwen. Local checks are in [Test](TEST.md). Release builds are in [Image](IMAGE.md).
