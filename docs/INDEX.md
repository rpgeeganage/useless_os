<p align="center">
  <img src="logo-banner.png" alt="Useless OS" width="420">
</p>

# Useless OS documentation

[Home](../README.md) · [Branch status](RELEASE_READINESS.md) · [What still needs testing](LIMITS.md)

**Start with a log and finish with a file you can check.** The [run 27 example](../examples/bench/README.md) takes you from a camera disconnect to the fault that stayed open. The offline walkthrough needs only Python.

## Pick a route

| If you are… | Start | Then |
| --- | --- | --- |
| Trying the project | [First boot and credentials](LEARN.md) | [Operator guide](GUIDE.md) |
| Writing a client | [A2A, ACP and A2C](LEARN.md#6-call-the-device-as-an-external-agent) | [Caller permissions](POLICY.md#caller-routes) |
| Building an appliance | [Choose a profile](../profiles/README.md) | [Docker](DOCKER.md) · [ISO, VM and Pi](IMAGE.md) |
| Reviewing a change | [How requests run](HOW_IT_WORKS.md) | [Architecture](architecture.md) · [Development plan](DEVELOPMENT_PLAN.md) |
| Evaluating a bench | [Test guide](TEST.md) | [Pilot](PILOT.md) · [Release readiness](RELEASE_READINESS.md) |

## Look something up

| Question | Reference |
| --- | --- |
| What arguments does this action take? | [CLI and action catalog](CLI.md) |
| What does the agent know how to do? | [Skill catalog](SKILLS.md) |
| Why was an action refused? | [Policy and approvals](POLICY.md) · [Capacity](architecture.md#capacity-ranks) |
| Which files do I need to keep? | [State and backup](STATE.md) · [Signed inputs](TRUSTED_SOURCE.md) |
| Which model will answer, and is it ready? | [Drivers and readiness](LLM.md) |
| Which claims have evidence? | [Limits](LIMITS.md) · [Verification record](RELEASE_READINESS.md) |

## The product in one page

The **owner** is the resident agent. It can talk to you, a client or an editor. Its **model** suggests actions. The **runtime** (the `useless` binary, also called the body) checks each request and runs the handler. A **skill** is a signed set of instructions. An **action** is a specific operation such as `file.read`. Seeing a skill in the catalog grants no permission.

A **guest** works on the device under a narrower policy. A **named caller** connects from a client with a token. Its enrollment identifies the workspace across protocols. Its conversation history also depends on the channel and session.

## Bench and development

Development includes the host stub, [Core without weights](DOCKER.md#build-core) and a local model image. A development operator can also [configure Remote](LLM.md#configure-remote). Bench restricts the runtime to twelve actions and local inference. Keep their state and trusted inputs separate. The [profile guide](../profiles/README.md) maps each build to its inputs.

These pages describe the `v0.1.0` branch. The package version and a published tag answer different questions. See [release readiness](RELEASE_READINESS.md) for the revision under review.
