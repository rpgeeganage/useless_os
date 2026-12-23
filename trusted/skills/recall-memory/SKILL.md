---
name: recall-memory
description: Reads or searches agent memory. Use when the user asks what you remember.
compatibility: Useless OS. The mind requests typed body actions. There is no shell.
---

# recall-memory

When the user asks what you remember, ask the body for memory.read with no target, or memory.find with the search text.
If they name one memory, ask the body for memory.read with that name in target.
If they want you to forget, ask the body for memory.forget.
