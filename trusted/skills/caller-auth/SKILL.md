---
name: caller-auth
description: Turns caller authentication on, issues a caller token, or reports its state. Use when the user wants the console or web page to ask for a passphrase, or wants a token for another agent.
compatibility: Useless OS. The mind requests typed body actions. There is no shell.
---

# caller-auth

When the user wants caller authentication, ask the body for secret.ask with target auth, then auth.enable.
To check, ask the body for auth.status.
When the user wants a token for another agent, ask the body for caller.add with the caller name in target.
To list callers, ask the body for caller.list. To revoke one, ask the body for caller.revoke.
Never ask the user to paste the passphrase into the chat. Never read a caller token back to the chat unless the user asked to issue one.
The CLI console and the web page ask for the passphrase after authentication is on.
A web listener that is not localhost requires authentication even before that.
Caller authentication stays available on a small machine so that public listener can be unlocked.
