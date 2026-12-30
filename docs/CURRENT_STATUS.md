# Current status and honest scope

[Home](../README.md) · [Docs index](INDEX.md) · [Evaluation guide](EVALUATION.md) · [Verification record](RELEASE_READINESS.md)

This page is the short answer to “what can I rely on today?” Keep it beside the longer historical records when reviewing a build.

## Published release

| Item | Current fact |
| --- | --- |
| Published version | [Latest release](https://github.com/rpgeeganage/useless_os/releases/latest) |
| Release source | The tag on the latest release. Its manifests record the exact commit. |
| Release focus | The experimental software factory, private verification, typed agent workflows, the Debian capability contract and the OpenClaw bridge |
| Supported OS direction | Debian-first |
| Evaluation | Experimental. Run the evaluation guide for evidence from the build you are using. |

Use the latest release or `main` to try the [software factory](SOFTWARE_FACTORY.md), Debian capability contract, OpenClaw MCP bridge, local deployment workflow and updated [operator console](GUIDE.md#web-console). They remain experimental.

## Current main work

Useless OS represents the computer as an agent. Its public card advertises a conservative preview. Each named caller checks the tools available to its own credential. [Workspace separation](LIMITS.md#isolation-between-agents) applies to named protocol clients. Process isolation applies to managed sandbox work. Ordinary callers share the service runtime.

**[First job](FACTORY_HOWTOS.md#verify-your-first-job).** A paired or resident agent can check one task with `factory.onboard`, then require a specific [isolation boundary](ISOLATION.md) on the job. The [live and physical validation tracker](VALIDATION.md) separates scripted onboarding from independent adoption. A new device still needs an approved runtime and initial caller trust.

**[Agent task coverage](FACTORY_HOWTOS.md).** The reviewed client and website use one [task index](../src/factory/tasks.json). The device advertises its installed recipes through `factory.discover`. Local Docker checks exercised the two-job paired probe, an authenticated repair and verification of its evidence outside the device. The verifier rejected changed evidence, a different job and an unexpected key. The [paired reviewer trial](FACTORY_HOWTOS.md#add-a-reviewer-role) also installed a role and received an A2A reply from a local model with a larger context window. This checks the handoff. Review quality requires separate evaluation. Initial trust, runtime preparation and explicit publication authority remain separate from routine jobs.

**[Repository workflows](FACTORY_WORKFLOWS.md).** An agent can request a multi-file change or supply proposed edits. A local Docker test reproduced a refund bug, rejected a candidate on private cases, verified the repair and checked signed evidence. It also exercised a separate local review branch, duplicate publication, tamper refusal and two authenticated clients. Another run verified executable renames, deletions, a worker fingerprint and a dependency inventory. Interrupting the CLI during checks and explicitly resuming verified the saved candidate. The synthetic alert test used scripted specialists and retried a failed OTLP signal after a service restart.

**[Local model trial](FACTORY_HOWTOS.md#delegate-a-fix-to-a-local-model).** A synthetic refund issue passed the Docker pipeline using a local GGUF model through a loopback endpoint. The resident builder and two separate A2A peer processes shared that model. A real local OpenTelemetry Collector received logs, metrics and traces. This is one task, with no production traffic or hosted inference. GitHub publication uses local API fixtures. A [live draft command](FACTORY_HOWTOS.md#turn-an-issue-into-a-draft) is available. Live GitHub publication, production incident intake and these new pipelines on OpenShell remain unverified.

**[Application lifecycle](FACTORY_APPLICATIONS.md).** A provisioning agent prepared an inventory counter on a local Docker host. It passed delivery, cancellation, a scheduled restore drill and signed handoff to a second temporary device home. SQLite, PostgreSQL and MySQL each passed the [service contract exercise](validation/applications.json). Independent onboarding, a real second host, physical boards and production reliability remain open.

**[Factory programs](FACTORY_AUTONOMY.md).** A local Docker trial exercised scripted specialists, two repositories, a rejected group, release recovery, a canary and a tested rollback. Five builder contracts ran through on-demand invocation. A second temporary identity accepted matching shared build bytes and refused a damaged cache. Both ran on the same host. Agents can [extract metrics](FACTORY_OPERATIONS.md#extract-aggregate-metrics) as scoped JSON or Prometheus text.

**[Continuous delivery](FACTORY_CONTINUITY.md).** Approved programs can retain signed inputs, continue from the active change, operate stateful routes, apply resource budgets and attempt a bounded repair. [Local Docker trials](validation/continuity.json) exercised concurrent service, a failed canary and a failed migration. Independent onboarding and production recovery remain open.

**[Application templates and maintenance](FACTORY_MATURITY.md).** Four local Docker starters produced checked responses. An offline dependency update passed, a missing version blocked further work and the active worker remained available. Agent-requested record backup and restore, real service canary traffic and timeout recovery passed locally. Disk pressure and interrupted migration were simulated. Device loss and target alerts have automated fixture coverage. Multi-host resilience and production service levels remain unverified.

**[Factory operations](FACTORY_OPERATIONS.md).** Disposable preparation returns builder and dependency checks and a draft pipeline. A private controller can queue work across enrolled profiles, keep project decisions and promote or roll back verified standalone Python workers. The [local benchmark](validation/controller.json) uses scripted repairs and two services on one engine. The gVisor adapter still needs a live runsc trial.

**[Hardware selection](FEATURES.md).** One runtime scales from one job to four across enrollments. A device can limit features further. The optional Kata adapter refused to run against a Docker engine without Kata registered. Actual microVM execution and physical Pi testing remain pending.

An internal or paired agent can [submit one job](SOFTWARE_FACTORY.md#delegate-one-job). `factory.submit` builds and tests an approved Python, Make, Rust, Go or Node.js project before it can run. `sandbox.run` accepts Python code only on devices with explicit opt-in. `factory.solve` adds optional model generation and one repair attempt for small Python goals with caller-supplied tests and an expected result. All three use fresh sandboxes on the selected managed runtime, support output checks and attempt automatic cleanup. An agent can inspect progress and request cancellation. A maintainer still provisions the runtime and approves sources or inline execution. The calling agent supplies the acceptance criteria and decides what to change if the repair fails. Production rollout stays separate.

A paired agent can also define a role, select a prebuilt worker or keep a managed worker for repeated tasks. Native workers use service permissions. The role handoff uses A2A and needs a model for reasoning.

**Operator view and local Docker check.** The [Factory console](GUIDE.md#monitor-the-factory) shows device-wide stage timings, attempts, verification and cleanup. Operators can check connectivity, open configured web dashboards, request cancellation or retry cleanup. The local Linux container test exercised Python jobs, test failures, answer mismatches, recovery from a bad generated draft, two failed attempts, caller boundaries, monitoring and removal. The Python generation test used a scripted model. Separate [builder checks](FACTORY_HOWTOS.md#build-a-project-offline) ran all five example projects in Docker. The [isolation check](FACTORY_HOWTOS.md#check-sandbox-isolation) verified two clean non-root Docker runs. The [device skills](SKILLS.md#run-the-software-factory) and [client skill](../skills/software-factory/SKILL.md) describe the shared workflow.

**Previous live OpenShell check.** Two named A2C clients exercised an authenticated OpenShell gateway in a Debian ARM64 VM. Python and Make builds from local Git archives passed. A separate Python build fetched the published example directly from GitHub. All three returned the expected failing test name from a sample log. A broken test suite blocked installation. The second caller could not inspect, run or remove the first caller’s project. The checks covered direct local submission, paired A2C, the reference client, a resident A2A command, queued cancellation, duplicate requests, a mismatched answer, failed inline tests and confirmed cleanup. A scripted loopback model drove a failed first attempt, a successful repair in a fresh sandbox and a separate two-failure stop. The sandbox runs were real. Model quality with a live provider remains unmeasured. See the [reproduction steps](OPENSHELL.md#verify-a-live-deployment). This exercises the managed backend on a VM. Physical Pi boot remains unverified.

The bridge forwards permitted actions through authenticated A2C. A2C excludes the separate [local deployment lifecycle](AGENT_DEPLOYMENT.md). The operator reviews and stages long-running programs. That supervisor provides no artifact verification or sandbox.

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
