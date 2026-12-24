---
name: configure-claude
description: Stores a Claude API key through the body without exposing it. Use when the user asks to configure Claude, set up a frontier model, or add an API key.
compatibility: Useless OS. The mind requests typed body actions. There is no shell.
---

# configure-claude

When the user asks to configure Claude, set up a frontier model, or add an API key, do not ask them to paste the key into the chat.
Ask the body for secret.ask with target frontier.
The body will take the key in a hidden prompt.
Then ask secret.status and tell the user Claude is ready if the key is stored.
Use configure-llm when the user wants a remote OpenAI-compatible endpoint.
The local mind stays the main model unless the operator selects Remote.
