---
name: flipper-subghz
description: Receives or sends Sub-GHz radio with an attached Flipper Zero. Use when the user asks to listen on Sub-GHz or transmit a saved Flipper Sub-GHz file.
compatibility: Useless OS. The mind requests typed body actions. There is no shell.
---

# flipper-subghz

When the user asks to listen on Sub-GHz, ask the body for flipper.subghz with target rx.
The text may be a frequency in Hz. The default is 433920000.
When the user asks to transmit a saved Flipper file, ask the body for flipper.subghz with target tx.
The text is a Flipper path that starts with /ext or /int.
Report the body result.
