# Current status and honest scope

[Home](../README.md) · [Docs index](INDEX.md) · [Evaluation guide](EVALUATION.md) · [Verification record](RELEASE_READINESS.md)

This page is the short answer to “what can I rely on today?” Keep it beside the longer historical records when reviewing a build.

## Published release

| Item | Current fact |
| --- | --- |
| Published version | `v0.1.2` |
| Release commit | [`27e9463`](https://github.com/rpgeeganage/useless_os/commit/27e94634ea52e6bbce4450ea54895198a9dcc119) |
| Release focus | Agent-guided setup, verified Core packaging and the documented Docker, ISO, VM and Pi-image workflows |
| Supported OS direction | Debian-first |
| Evaluation | Experimental. Run the evaluation guide for evidence from the build you are using. |

The published release does not contain the newer Debian capability contract or the OpenClaw MCP bridge. Those features are current `main` work and must be checked from that checkout.

## Current main work

The current branch adds a typed A2C capability catalog for Debian devices, an experimental OpenClaw MCP bridge and an experimental agent deployment lifecycle. The bridge forwards approved capabilities through the authenticated A2C protocol. The deployment lifecycle can supervise a reviewed executable staged under the device deployment root, including on a matching Raspberry Pi or Debian cloud host. Neither feature runs a shell, installs OpenClaw from the network or certifies third-party skills.

The useful proof for this work is a read, a write, a readback and a trace showing the approved tool calls. A live OpenClaw Gateway run on your target configuration still needs to be performed. The earlier peer trial used a development stub and should not be described as a release-level OpenClaw certification.

## What is supported by evidence

- The Rust runtime, CLI and web listener have automated checks in the repository.
- The repository contains Docker, bootable-image and agent setup guides with verification steps.
- The capability API advertises the actions available to the caller and applies the device policy before execution.
- A permitted local operator can start, inspect, stop, restart and collect logs from a staged runtime. The A2C caller filter excludes deployment actions.
- The [current web console](GUIDE.md#web-console) separates A2C discovery, local deployment status, capacity, inference and file observations. These updates are on `main`.
- The deployment skill can accept a handoff from another agent for an `agent` or local `service` manifest, with an optional architecture check for small devices and cloud VMs.
- Local evaluation data collection is opt-in. It stays on the device until an operator exports it.
- QEMU evidence exists for the recorded images. Physical Raspberry Pi hardware remains unverified.

## What remains outside the supported claim

- A general-purpose cloud service or hosted multi-tenant control plane.
- Universal operating-system support. Debian is the supported target for the current capability work.
- A malware sandbox or a security guarantee for arbitrary files, plugins or agent skills.
- Artifact download, signature verification, resource limits and sandboxing for deployed runtimes.
- A managed cloud or hosted SaaS adapter. `service` currently means a local component supervised on the Useless OS computer.
- A claim that a model is accurate, autonomous or safe because it can call a capability.
- A live end-to-end OpenClaw result for every gateway, channel and plugin combination.

## How to make a current claim

1. Record the commit, profile, image digest and host architecture.
2. Run the relevant steps in [TEST.md](TEST.md) and [EVALUATION.md](EVALUATION.md).
3. For OpenClaw, follow [OPENCLAW.md](OPENCLAW.md) and save the tool trace plus file readback.
4. Compare the result with [RELEASE_READINESS.md](RELEASE_READINESS.md). That page contains historical evidence and must not be read as a blanket certification of every checkout.
