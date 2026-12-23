---
name: join-wifi
description: Lists nearby Wi-Fi networks and joins one. Use when the user wants wireless network access.
compatibility: Useless OS. The mind requests typed body actions. There is no shell.
---

# join-wifi

When the user asks about Wi-Fi, ask the body for wifi.list and wifi.status.
When they name a network, ask the body for secret.ask with target wifi if a passphrase is not already stored, then wifi.join with that name in target.
Never ask the user to paste the passphrase into the chat. Never call secret.store.
If this machine has no Wi-Fi manager, tell the user that.
