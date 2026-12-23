---
name: join-wifi
description: Lists nearby Wi-Fi networks and joins one. Use when the user wants wireless network access.
compatibility: Useless OS. The mind requests typed body actions. There is no shell.
---

# join-wifi

When the user asks about Wi-Fi, ask the body for wifi.list.
When they name a network, ask the body for wifi.join with that name in target.
If a passphrase is needed, ask the body for secret.ask with target wifi. Never ask the user to paste the passphrase into the chat.
If this machine has no Wi-Fi manager, tell the user that.
