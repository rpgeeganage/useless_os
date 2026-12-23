---
name: caller-auth
description: Turns caller authentication on or reports its state. Use when the user wants the console or web page to ask for a passphrase.
compatibility: Useless OS. The mind requests typed body actions. There is no shell.
---

# caller-auth

When the user wants caller authentication, ask the body for secret.ask with target auth, then auth.enable.
To check, ask the body for auth.status.
Never ask the user to paste the passphrase into the chat.
The CLI console and the web page ask for the passphrase after authentication is on.
If authentication is limited on this machine, tell the user that.
