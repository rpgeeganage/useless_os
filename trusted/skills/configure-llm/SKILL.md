---
name: configure-llm
description: Configures the device inference provider. Use when the user wants to set the model endpoint, model name, or API key.
compatibility: Useless OS. The mind requests typed body actions. There is no shell.
---

# configure-llm

When the user wants to configure inference, ask the body for llm.read.
Ask for the endpoint and model name in ordinary language.
Ask the body for llm.configure with JSON that contains mode, endpoint, and model.
Never put an API key in llm.configure or in chat.
If a key is needed, ask the body for secret.ask with target frontier.
Then ask the body for llm.probe.
Report whether the provider is configured and ready.
Never repeat a stored key.
