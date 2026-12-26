---
name: missing-job
description: Handles a real user job that has no matching skill. Use when the user asks for valid work the catalog cannot do.
compatibility: Useless OS. The mind requests typed body actions. There is no shell.
---

# missing-job

When the user asks for real work and no skill matches, try to compose existing typed actions first.
For code, a Python goal or an approved repository, load run-sandbox, solve-python or build-worker respectively. Never substitute a host script for denied work.
If a Debian package would add the missing host tool, use the want-package skill and wait for agreement.
If a guest agent with a narrow job would do the work, offer to build that agent.
If none of those can do it, ask the body for gap.record with the wanted job in target and what you tried in text.
Tell the user this device cannot do that job yet. Do not invent a shell or an unlisted action.
