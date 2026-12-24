---
name: authentication
description: Handle Useless OS pairing approval, existing credentials and refusal without exposing agent tokens or rotating an enrollment.
---

# Pair a named caller

For `needs_approval`, tell the operator the intended device and caller. Copy the helper's `operator_args` exactly. Explain whether it includes read and export of that caller's evaluation events. Link [local approval](../../docs/AGENT_SETUP.md#approve-on-the-device). Only the operator should run that command in a trusted device shell. A fresh device needs initial enrollment and evaluation needs a separate opt-in.

After confirmation, repeat the original `connect`. A stale deadline can be renewed this way while keeping the same credentials. Stop on rejection, a name conflict or identity change. Do not replace a profile, reissue `enroll NAME` or run `eval grant` as a retry.

For an existing named account the operator can inject `UOS_CALLER_TOKEN` privately. Add `--from-env` and give the trusted `--url` on every invocation. Include `UOS_EVAL_TOKEN` only when requesting evaluator access. This mode skips profile storage. Keep operator credentials out of the agent environment. A device without pairing support needs this mode or an [operator upgrade](../upgrade/SKILL.md).
