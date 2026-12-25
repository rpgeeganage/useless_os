# What should the next build prove?

[Useless OS](../README.md) · [Docs](INDEX.md) · [Recorded results](RELEASE_READINESS.md) · [Test guide](TEST.md) · [Pilot](PILOT.md)

## Goal

**Give an agent a persistent computer that other agents can use.** A client should be able to ask the machine for a direct measurement, delegate a job and retrieve a result later. A second caller should have its own workspace. The operator decides which actions the device permits.

The [test rig investigation](../README.md#why-did-the-test-stop) exercises those abilities together. In test run 27 the camera recovers before the disk fills. Test run 28 leaves the cause unknown. Check whether the resident agent can tell the difference and save a report that the original caller can read.

Start with [the reference client](../examples/bench/README.md). Use the [evaluation guide](EVALUATION.md) to compare builds and the [verification record](RELEASE_READINESS.md) for observations tied to a particular revision.

## Design decisions

| Decision | Consequence for the next change |
| --- | --- |
| The resident owner handles prompts. | Keep console, web, `intend` and agent turns consistent. Only the console handles `quit` and `exit` locally. The host stub echoes prompts. |
| The runtime checks each action. | Put parameter validation, permissions and side-effect checks in the handler and gate. A skill can advise an agent, never grant access. |
| The device owns its state. | Preserve the device identity, pinned inputs and signed generations across restart. Carry the caller identity through the owner and tool execution. |
| Workspace and history have different scopes. | Share files across protocols for one enrollment. Preserve session boundaries for conversations. Test revocation and re-enrollment. |
| Core, Local and Remote are deployment modes. | Core boots without weights. Local keeps a signed pack. Remote uses an explicit OpenAI-compatible provider when policy allows it. Check the actual mode and readiness. |
| Guests share the device. | Keep their workspace, memory and permissions separate. Recheck guest rights against installed policy after changes. |
| Debian supplies the operating environment. | Expose typed operations, including device facts and files. Keep execution tools on the direct operator path. A Flipper is a companion peripheral. |
| The browser is an operator console. | Keep Talk easy to return to. Test a narrow screen and a wide split view. Render browsing on the device. |
| Development and bench have different jobs. | Develop a capability with the wider profile. Review permission, isolation and recovery separately before considering a bench policy change. |

[Request walkthrough](HOW_IT_WORKS.md) · [Policy and approvals](POLICY.md) · [State layout](STATE.md) · [Profiles](../profiles/README.md)

## Feature ranks

A small machine should explain which tasks it can still perform. Keep capacity separate from policy, credentials and physical hardware. The [capacity table](architecture.md#capacity-ranks) describes the thresholds. Regression checks should cover each tier and low disk space, including a change after reboot.

## Build order

Use these checks when a build changes. Some have already passed for particular revisions. The [release record](RELEASE_READINESS.md) identifies the device, outcome and remaining gaps. Endurance, independent review and the pilot are optional follow-ups.

| Capability | Evidence to collect |
| --- | --- |
| **Fresh bench enrollment** | On an empty home, an operator can enroll locally, create two distinct named credentials, rotate one and revoke the other. Protected routes reject unauthenticated traffic before and after restart. No development volume or factory secret is needed. |
| **A real investigation** | Stage run 27, capture the A2A task, read back the report and demonstrate caller isolation. Repeat with run 28. A Development home with a configured remote provider can supply this evidence. Record model readiness separately from task latency. |
| **Interrupted work** | Stop a disposable device during a controlled test, recover it and reconcile the task, report and receipts. Show how the client distinguishes a completed retry from an unknown effect. |
| **Repeatable evaluation** | A live runner records each attempted case, refusal, failure, intervention and missing result. Keep reserved cases separate. Compare retrieved files with evidence. Running the command is not the same as a verified result: delivery needs a successful primary A2C read that matches the workspace file, isolation needs `PERMISSION_DENIED`, and `intervention` stays unmeasured unless an operator supplies it. |
| **Device endurance** | An actual sampler records a week on the same named device. Explain gaps and count restarts, manual interventions and time without a working model. |
| **Reproducible images** | Match the revision, profile, target, binary and model to every assembled image. Verify manifests and parts on both publication paths and boot each claimed target. |
| **Independent use** | An independent reviewer inspects a normal job, refusal and interruption. Five developers compare their existing method with the appliance and record repeat use. |

Local `enroll` can authenticate a fresh bench home without opening the listener. The [client](../examples/bench/client.py) already has a live mode. The [evaluation](../scripts/bench_eval.py) command can run the scored live cases. The [soak](../scripts/bench_soak.py) command still needs a live execution path.

## Status

### How the project got here

| Revision | Change worth tracing |
| --- | --- |
| `9d8118f` | Owner patrol and device facts, reminders and watches |
| [`v0.0.3`](https://github.com/rpgeeganage/useless_os/tree/v0.0.3) · `419b116` | A2A, ACP and A2C release. [Image workflow run 51371892991](https://github.com/rpgeeganage/useless_os/actions/runs/51371892991) belongs to this tag. |
| `6cee0eb` | Reduced remote model permissions for A2A and ACP |
| `48a33aa` and `5a4aa15` | Agent-job features and integration with the headless runtime. Several paths use fixtures or simulations. |
| `a6982d3` | Caller isolation, recovery and bench checks |
| `5801ca5` | Host job paths for the owner and named channels |
| `75d17d1` | Trusted-directory ownership for the unprivileged appliance and a larger development image context |
| `ed84418` | Core mode, provider selection and checks for requested output files |
| `015c90d` | Handling of escaped newlines and paraphrased recovery statements in reports |
| `c788dd3` and `ff80859` | Remote tool dispatch for large action sets and scoring for reports with headings |

### Earlier observations

These notes preserve earlier development experiments. Use them to choose regression tests. The relevant image, permissions and hardware have changed since some of these runs.

- **Browser and peripherals.** Earlier macOS checks covered a camera fallback, device-rendered browsing, a simulated camera frame, wide and narrow Talk layouts and token issue and revocation. A physical Flipper was unavailable.
- **Mail, speech and networking.** A local SMTP sink received messages. Speech recognition used whisper.cpp. A host Wi-Fi scan, a refused missing network, a simulated join, discovery and two local peers were exercised. Public mail delivery and a real join need separate checks.
- **Storage and inference.** The host restored memory after enabling its database lock and rebooting. Earlier Qwen experiments included local prompts and code execution. Current model requests cannot execute scripts or code. See [the permission rules](POLICY.md).
- **Boot.** A pre-authentication ARM64 ISO reached the kernel, systemd, hello, the public card and typed actions under QEMU. A warm A2A time query took about 76 seconds on that build. That single observation cannot predict current performance or verify current enrollment.

## Current verification

The [verification record](RELEASE_READINESS.md) separates host tests, model trials and device checks by revision. The [OpenClaw trial](RELEASE_READINESS.md#device) covered A2A messaging with a development stub and unauthenticated refusal. The [human pilot](PILOT.md) measures time to a checked answer on unfamiliar inputs.

## Next concrete step

Pick the behavior affected by a change. For model or scoring work, [run one case](EVALUATION.md#3-run-one-case) and inspect the returned file. For a broader comparison, keep the first attempts and [compare the same cases across builds](EVALUATION.md#6-compare-runs). For boot and hardware work, use the [device checks](TEST.md#3-what-host-tests-do-not-prove) and record the exact target.
