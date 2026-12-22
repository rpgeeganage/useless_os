# Development plan

This plan is the working contract for the current Useless OS cut. Update it as the build proceeds. Record actual outcomes, including failed or unrun checks.

## Goal

Finish the first Useless OS cut: a device with its own mind, and a small civilization of agents on top of it.

The operator talks in ordinary language. The body does not parse that language. The owning agent reads trusted skills, asks the body for gated actions, and answers the user. A user can say "build this agent" and the owning mind creates a guest agent with a job. The body owns every guest and can kill it.

## Design decisions

1. Console lines except `quit` and `exit` are user prompts to the agent.
2. The body does not map phrases to actions or skills. The stub test driver also does not map phrases.
3. Skills load only from the signed trusted source and the vault.
4. Skills follow the Agent Skills standard: `skills/<name>/SKILL.md` with `name` and `description` frontmatter.
5. The agent sees a skill catalog, then loads one skill with `skill.read`. Frontier enhancement receives the same catalog.
6. A skill is advice. Policy and the gate remain authority.
7. Kernel work stays typed body actions. MCP is out of this cut.
8. Everyday file jobs are body actions: write, append, delete, copy, move, make folder, find.
9. Frontier setup happens in the terminal. The body captures the API key. The key never enters model context.
10. Local Qwen stays the main mind. Frontier setup stores a key and does not replace the local model. The local mind may request `mind.enhance` for hard work. Trivial work stays on the local mind.
11. Host tests use the stub driver as a stand-in agent.
12. Docker remains the test vehicle.
13. A free agent harness is not the OS.
14. Guest agents are natural-language programs owned by the body. Each guest has a name, a job, a folder, and a reduced policy.
15. Guests cannot build other agents, store secrets, enhance with frontier, or change policy. The owner can tell a guest to work and can kill it.
16. One model runs at a time. Guest turns share the device mind through a body lock.

## Status

| Item | State |
|---|---|
| Agent console as user prompt | Done |
| Signed skills and catalog | Done. 31 Agent Skills folders, each with `SKILL.md` |
| Everyday body actions | Done |
| Skill pack for every user job | Done. Official `skills-ref validate` passed for all 31 skills |
| Hidden frontier secret setup | Done. Enhancement only, local mind stays signed |
| Guest agent civilization | Done. Build, tell, list, kill |
| Phrase maps in stub | Removed |
| Tests | `cargo test`: 2 unit tests and 24 integration tests passed |
| Docs | Updated for the Agent Skills layout |
| Host smoke | Passed. `skill.list` returned 31 catalog lines. `skill.read help` returned the vault `SKILL.md`. `intend "goto my home folder"` returned `stub heard: ...` and did not change cwd |
| Docker rebuild | Done. Image contains 31 `SKILL.md` files after `.dockerignore` was fixed |
| Docker local-model smoke | Passed. `do skill.list` and `do skill.read help` worked. `intend "what can you do"` used the help skill and answered in ordinary language. `intend "goto my home folder"` replied `I'm now in your home folder.` |
| Secondary validation | Rechecked this Agent Skills cut. Pass. Skill pack is 31 folders |
| Stale validator follow-up | An earlier validator saw an empty image skills directory and host `intend` that only echoed. The image now ships 31 `SKILL.md` files. Host `intend` still echoes because the stub does not parse language. README host examples now use `do` for typed actions |

## Next concrete step

The Agent Skills cut is in the working tree. Commit only if asked. Live frontier `mind.enhance` is still unrun.
