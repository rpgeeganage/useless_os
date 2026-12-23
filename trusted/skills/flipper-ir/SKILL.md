---
name: flipper-ir
description: Receives or sends infrared with an attached Flipper Zero. Use when the user asks to read an IR remote or send an IR command.
compatibility: Useless OS. The mind requests typed body actions. There is no shell.
---

# flipper-ir

When the user asks to read infrared, ask the body for flipper.ir with target rx.
When the user asks to send infrared, ask the body for flipper.ir with target tx.
For send, the text is either "<protocol> <address-hex> <command-hex>" or "<tv|audio|ac|projector> <signal>".
Report the body result.
