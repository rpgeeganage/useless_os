<p align="center">
  <img src="logo-banner.png" alt="Useless OS" width="420">
</p>

# Useless OS documentation

[Home](../README.md) · [Quickstart](../README.md#quickstart) · [Current status](CURRENT_STATUS.md) · [Debian agent API](DEBIAN_AGENT_API.md) · [Agent deployment](AGENT_DEPLOYMENT.md) · [OpenClaw example](OPENCLAW.md) · [Evaluation guide](EVALUATION.md) · [Recorded results](RELEASE_READINESS.md)

[Agent handoff](AGENT_HANDOFF.md) · [Sandbox jobs](SANDBOX_JOBS.md) · [For agents](https://useless-os.github.io/agents/) · [JSON directory](https://useless-os.github.io/agents/index.json) · [Markdown guide list](https://useless-os.github.io/llms.txt)

[Check a proposed fix](PR_VERIFICATION.md) · [Prepare a verifier host](VERIFIER_HOST.md) · [Run a blinded trial](PR_TRIAL.md)

## What is Useless OS?

Useless OS gives a resident AI agent a Debian computer. It keeps files and memory on the device, works with a local or remote model, and serves other agents. You set the policy that limits what each request can do.

## Why give the agent its own machine?

The work can stay next to the equipment and data. A client can disconnect and later use the same named account to retrieve a saved file. The [state guide](STATE.md#who-owns-a-file) explains which files and conversations follow each caller. For containers, [keep both volumes](DOCKER.md#storage-and-cold-start) across replacements.

## What can it do?

| Goal | Try it | What you can check |
| --- | --- | --- |
| Verify the first factory job | [First run](FACTORY_HOWTOS.md#verify-your-first-job) | Check the caller, run one calculation and reconnect to the result. |
| Require a sandbox boundary | [Isolation architecture](ISOLATION.md) | Request a container, gateway, gVisor or Kata microVM and verify the actual route. |
| Track live and hardware checks | [Validation tracker](VALIDATION.md) | See recorded evidence, pending checks and how to report a result. |
| Inspect the operator console | [Web console](GUIDE.md#web-console) | Check profile, inference, A2C permissions and the operator’s files. |
| Inspect the device | [First boot](../README.md#try-the-development-host) | Read free space and find a note after another boot. |
| Let an agent set itself up | [Agent skill](../SKILL.md) · [Operator steps](AGENT_SETUP.md) | Approve one named workspace and verify live tools and file readback. |
| Install another agent | [Software factory](SOFTWARE_FACTORY.md) | Define a role or select and run a reviewed worker. |
| Repair an approved project | [Factory workflows](FACTORY_WORKFLOWS.md) | Follow an incident through a multi-file change, private checks, signed evidence and optional review branch. |
| Set device limits | [Hardware and feature flags](FEATURES.md) | Inspect eligibility, container quotas, queue limits and feature overrides. |
| Check a proposed fix privately | [Private check](FACTORY_HOWTOS.md#check-a-proposed-fix-privately) | Check readiness with the `private-check` task and read back the original verdict or its pinned receipt outcome. |
| Draft and review a private check | [`check-draft`](FACTORY_HOWTOS.md#draft-and-review-a-private-check) | An approved draft reference and a role as author, reviewer or builder. |
| Check a private pull request | [`pr-check`](FACTORY_HOWTOS.md#check-a-private-pull-request) | An approved project reference and a pull request number. |
| Propose an objective from an issue | [`issue-proposal`](FACTORY_HOWTOS.md#propose-an-objective-from-an-issue) | An approved project reference, an issue number and its exact revision. |
| Propose a dependency fix | [`dependency-proposal`](FACTORY_HOWTOS.md#propose-a-dependency-fix) | An approved scan reference and one blocking finding ID. |
| Explain review eligibility | [`review-eligibility`](FACTORY_HOWTOS.md#explain-review-eligibility) | An approved eligibility reference, an existing objective of this caller and the full head revision. |
| Run a blinded study | [`study`](FACTORY_HOWTOS.md#run-a-blinded-study) | An approved study reference, a caller-chosen study ID and one role as author, replayer or scorer. |
| Compare recorded results and costs | [`comparison`](FACTORY_HOWTOS.md#compare-recorded-results-and-costs) | An approved comparison reference and one of reviewer, agents or pilot. |
| Inspect stored host evidence | [`host-evidence`](FACTORY_HOWTOS.md#inspect-stored-host-evidence) | An approved host evidence reference. |
| Rehearse a rollout | [`rollout-rehearsal`](FACTORY_HOWTOS.md#rehearse-a-rollout) | An approved rehearsal reference, the expected generation and the merged revision and archive digest. |
| Rehearse recovery end to end | [`recovery-rehearsal`](FACTORY_HOWTOS.md#rehearse-recovery-end-to-end) | An approved recovery rehearsal reference. |
| Rehearse a verifier restore | [`restore-rehearsal`](FACTORY_HOWTOS.md#rehearse-a-verifier-restore) | An approved restore rehearsal reference. |
| Report device continuity | [`device-continuity`](FACTORY_HOWTOS.md#report-device-continuity) | An approved device continuity reference. |
| Review a rendered infrastructure plan | [`infra-review`](FACTORY_HOWTOS.md#review-a-rendered-infrastructure-plan) | An approved infrastructure review reference. |
| Read recovery or incident status | [Recovery and incident status](FACTORY_CONTINUITY.md#recovery-and-incident-status) | Inspect an interrupted operation or incident delivery. |
| Use a typed workflow | [Typed workflows](AGENT_HANDOFF.md#typed-workflows) | Run approved checks, reviews and rehearsals by reference. |
| Choose a factory task | [Task index](../src/factory/tasks.json) · [Preflight](../skills/factory-preflight/SKILL.md) | Find the agent skills, required inputs and callable actions. Check the paired device. |
| Start and operate an application | [Templates and maintenance](FACTORY_MATURITY.md) | Draft a program, reconcile upstream edits, schedule work, verify a backup and evaluate service targets. |
| Maintain a service | [Continuous delivery](FACTORY_CONTINUITY.md) | Apply budgets, serve a stateful route, measure a canary and inspect recovery. |
| Run an approved program | [Program setup and delivery](FACTORY_AUTONOMY.md) | Give the computer one objective, verify a group and operate a canary. |
| Extract monitoring data | [Factory metrics](FACTORY_OPERATIONS.md#extract-aggregate-metrics) | Read scoped JSON, scrape Prometheus or use a textfile. |
| Coordinate factory work | [Factory operations](FACTORY_OPERATIONS.md) | Inspect source, restore approved wheels, measure coverage, schedule jobs and roll back workers. |
| Operate an application | [Application lifecycle](FACTORY_APPLICATIONS.md) | Provision an approved project, simulate a change, choose storage, control delivery and verify recovery. |
| Follow a complete task | [Factory how-tos](FACTORY_HOWTOS.md) | Run code, build offline, repair a project, check evidence, publish for review, recover or trace a job. |
| Delegate one software job | [Resident and external requests](SOFTWARE_FACTORY.md#delegate-one-job) | Submit a goal with tests, Python code or an approved project. Check the result, cancel or reconnect. |
| Monitor software jobs | [Factory console](GUIDE.md#monitor-the-factory) | Check the runtime, inspect timing and results, open dashboards or retry cleanup. |
| Build a project from source | [Docker, OpenShell, gVisor or Kata](OPENSHELL.md) | Create a sandbox, build and test a pinned repository, run the worker and verify cleanup. |
| Hand off a local agent or service | [Deployment API](AGENT_DEPLOYMENT.md) · [Deployment skill](../skills/agent-deployment/SKILL.md) | Prepare a manifest. An authorized local operator stages the executable, starts it and checks status and logs. |
| Ask an agent for an image | [Image requests](AGENT_SETUP.md#prepare-an-image) · [Build details](IMAGE.md) | Choose a verified release download, GHCR pull, Docker build or bootable disk build. |
| Review a security alert | [Fictional sign-in log](LIMITS.md#review-a-security-alert) | Check that the report distinguishes denied attempts from unknown outcomes. |
| Connect an agent | [Protocol examples](LEARN.md#6-call-the-device-as-an-external-agent) | Discover the device, call a tool and inspect a task by ID. [OpenClaw on Debian](OPENCLAW.md) |
| Delegate an investigation | [Example investigation](../README.md#why-did-the-test-stop) | Compare a sample log with its expected report. A second log omits the cause. |
| Build an appliance | [Profiles](../profiles/README.md) · [Docker](DOCKER.md) · [ISO, VM and Pi](IMAGE.md) | Check the installed driver, policy, build revision and boot evidence. |

## How can I check the results?

[Start offline](EVALUATION.md#1-check-the-examples-offline) to validate the fixtures. When a model is available, [prepare a test device](EVALUATION.md#2-prepare-a-disposable-device), run one case and read back the actual file. The guide also covers comparing two builds. For an optional human trial, use [fresh, unseen cases](PILOT.md).

To see what happens during everyday use, [collect local evaluation data](ONLINE_EVAL.md). Inspect failed deliverables, export a sample and replay an approved synthetic check. Collection is off by default.

To give a second agent read-only access, [issue an evaluator token](EVAL_API.md). The same HTTP and A2C interfaces work on Docker and standalone devices.

| I need to… | Read |
| --- | --- |
| Set up a device and authenticate | [First boot and credentials](LEARN.md) · [Operator guide](GUIDE.md) |
| Find an action or a skill | [CLI and action catalog](CLI.md) · [Skill catalog](SKILLS.md) |
| Understand a refusal | [Policy and approvals](POLICY.md) · [Capacity](architecture.md#capacity-ranks) |
| Back up the device or change signed inputs | [State and backup](STATE.md) · [Trusted source](TRUSTED_SOURCE.md) |
| Select a model or diagnose readiness | [Drivers and providers](LLM.md) · [Current limits](LIMITS.md) |
| Follow a request through the code | [Request walkthrough](HOW_IT_WORKS.md) · [Architecture](architecture.md) |
| Give a coding agent a bounded implementation task | [Capability handover plan](AGENT_CAPABILITY_PLAN.md) · [Debian agent API](DEBIAN_AGENT_API.md) |
| Review a change | [Test guide](TEST.md) · [Recorded results](RELEASE_READINESS.md) · [Development plan](DEVELOPMENT_PLAN.md) |

## Terms used in the guides

The **owner** is the resident agent. A **guest** shares the device and model under a narrower policy. A **named caller** connects with its own token. Its enrollment identifies the workspace across protocols. Conversation history also depends on the channel and session.

A **skill** gives the agent instructions. An **action** is an operation such as `file.read`. The **runtime** (the `useless` binary) checks each request before running a handler. Reading a skill grants no permissions.

**Development** includes the host test driver, Core without weights and the Local model image. A permitted development device can also [use a remote provider](LLM.md#configure-remote). **Bench** restricts the runtime to twelve actions and local inference. Keep each profile's state and trusted inputs separate.
