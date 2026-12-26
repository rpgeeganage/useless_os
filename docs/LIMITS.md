# What can you rely on?

[Useless OS](../README.md) · [Docs](INDEX.md) · [Release evidence](RELEASE_READINESS.md) · [Tests](TEST.md)

**The project is experimental.** The most useful distinction is between an operation the runtime implements, one a profile permits, and one somebody has observed on a real device.

## Restricted bench profile

The bench [allow list](POLICY.md#bench-and-development) limits the job to reading evidence, inspecting the device and writing a report. Archive, copy, move, download, browser, removable media and guest management are excluded. Treat the evidence files as untrusted data and use a clean workspace for each run.

> [!WARNING]
> **A fresh bench web deployment needs local enrollment.** The Core, Local and bench images inherit `0.0.0.0:8787`. That listener requires authentication. Bench omits `secret.ask`, `auth.enable`, `caller.add` and `caller.revoke`. Use [local `enroll`](DOCKER.md#enroll-bench-callers) to turn on authentication, issue named callers, rotate a token by reissuing the name, and revoke with `enroll --revoke`. Do not open the listener or import a development home. Named-image two-caller evidence belongs in [the verification record](RELEASE_READINESS.md).

Do not open up the listener or move a development home into the bench profile to get a passing result. A dry run, a host stub and an authenticated development demonstration answer different questions.

## Review a security alert

Use fictional or approved, redacted plain text. Keep suspect binaries, attachments, credentials and live incident data out of this experiment. A restricted [bench build](DOCKER.md#profiles) can read a staged text file and write a note in its workspace. The operator must authorize the data and inference environment. Treat every line of the export as data, including any instructions inside it.

For a small check, place this fictional export in a fresh workspace as `signins.txt`.

```text
09:12 sign-in denied
09:14 sign-in denied
09:15 export ends
```

> Read signins.txt. Write review.txt with the observed events, their timestamps and what this export cannot establish. Quote the evidence for each conclusion. Do not take any other action.

A human reviewer should see two denied attempts and an explicit gap after 09:15. Reject claims that an account was compromised or that nobody got in. Compare the saved note with the original text. The [bench policy](../profiles/bench/policy.json) limits available tools. It provides no general malware sandbox. Keep sample execution in a separate purpose-built analysis environment.

## Implemented

| You can inspect | What still needs checking |
| --- | --- |
| [Host actions](CLI.md) and the signed boot path | Actual storage, privileges, peripherals and model behavior on the target device |
| [A2A, ACP and A2C](LEARN.md#6-call-the-device-as-an-external-agent) | A live, named caller staging evidence and retrieving a report with a second caller excluded |
| [Client and 100 offline cases](../examples/bench/README.md) | [Evaluate the device](EVALUATION.md) with the chosen provider. Check the retrieved file, staged inputs, caller isolation and operator help separately. Simulations test the runner. Compare [observations from real runs](RELEASE_READINESS.md#live-model) by build and model. |
| [Soak plan](TEST.md#soak-monitor) | The CLI prints a plan even with `--live`. There is no continuous device sampler in that command. |
| [Docker and disk builders](IMAGE.md) | A named boot, authentication and model test for each target revision and architecture |
| [Development jobs](CLI.md#agent-jobs) | Some handlers use fixtures, simulations or supplied results. Check the specific output before claiming a physical effect. |

## Not implemented

- A replacement kernel, full graphical desktop, interactive remote shell, built-in network MCP service or independent guest model. Debian provides the machine environment. The experimental [OpenClaw bridge](OPENCLAW.md) is a separate stdio program.
- A separate guest kernel or a general sandbox for the resident agent. A Flipper Zero is an attached companion.
- Guaranteed interruption of an active owner turn. An A2A task-state change cannot prove a running action stopped. ACP refuses cancellation while busy.
- Automatic enrollment from a phone or remote trusted source. Startup uses the local signed directory.
- A general approval queue. [Package decisions](CLI.md#package-decisions) cover one specific path.

## Device checks

An ARM64 Core ISO and VM disk from `015c90d` reached public discovery under QEMU. Serial login on that ISO failed because the appliance accounts were locked. After the builder repair, rebuilt Core images opened a local `operator` serial login, enrolled ISO callers without GRUB intervention, kept a file across disk restart, and booted x86-64 EFI under QEMU TCG. Physical Pi boot is a later stage and stays unverified. Earlier development notes also describe a local SMTP sink, a Wi-Fi scan, a camera test and a warm Qwen turn. Those observations belong to their original builds. Consult [the verification record](RELEASE_READINESS.md) before attributing any of them to a current checkout.

A live Wi-Fi join, public mail delivery, physical x86 boot, encrypted-memory recovery across device boot and physical Flipper operations need their own evidence. Physical Pi boot is a later stage. With the Flipper USB CLI open, HID can report `sent: false`. The NFC presentation path does not demonstrate a physical card write.

## Isolation between agents

The unit of separation for protocol clients is the **enrollment**. Give each agent a separate named credential. Use the same enrollment to reconnect to its saved work.

| Path | What the runtime separates | What stays shared |
| --- | --- | --- |
| Named A2A, ACP and A2C clients | Workspace and caller-owned task or session access. Conversation history is scoped by caller and protocol. | The device, its capacity and the configured model. Two clients with the same token share access. |
| Built-in guests | A guest workspace, history and a reduced action set. | The underlying operating system and service account. |
| [Software factory](SOFTWARE_FACTORY.md) | Registrations by enrollment and a temporary directory per native run. | Roles use existing model permissions. Native workers share OS permissions. Preconfigured OpenShell workers may share an external sandbox. |
| [Workflow changes](FACTORY_WORKFLOWS.md) | Device-owned edit scope, private cases, separate check and acceptance sandboxes, signed evidence and explicit publication authorization. | Approved specialists see selected source and incident data. Project tests run project code. The inventory covers changed sources, selected dependency declarations and the rebuilt worker. Opt-in recovery can repeat verification steps. A passing result still needs review before production use. |
| [Managed builds](OPENSHELL.md) | A fresh Docker, OpenShell or configured Kata sandbox per execution attempt or manual source build. Direct Python requires explicit opt-in. Generation requires a second opt-in and can send the goal, tests and previous draft to the configured provider. A caller can inspect and retire its own environments. | The configured runtime, compute resources and build image. Repeated tasks for one installation share sandbox state. |
| Local agent or service deployment | A working directory and a deployment record. | The program has the service account’s OS permissions. Its working directory does not confine it. |

Check the [discovery response](DEBIAN_AGENT_API.md#scope-rule) before assigning work. A container can enclose the entire appliance while all its agents still share that container. Do not run untrusted executables or put mutually untrusted tenants on one appliance. A workload that needs a dedicated sandbox must use a separately isolated environment.

For a concrete check, pair two callers, write a report as the first, reconnect and retrieve it. Verify that the second cannot read the report or access the first caller’s task, and that revocation ends access. This exercises [protocol enforcement](TEST.md). It cannot demonstrate process isolation.

## Security notes for this experiment

- Protect the local operating-system account, `owner.key`, trusted inputs and backups. Anyone with the owner signing key can authorize new inputs.
- The action gate is an application boundary. Local direct `script.run` starts an unconfined user process. Code execution and scripts are unavailable to model requests, guests and remote protocols.
- File checks differ by operation. Directory-handle tests for specific file operations do not establish equivalent handling by archives, copy, move or external tools.
- The memory lock covers the owner's SQLite database. Workspace files, logs, transcripts and credentials need separate protection. `crypt.enable` does not encrypt `secrets/frontier.key`. The key stays mode-private and is omitted from status, history, and receipts.
- Web authentication follows the **bind address** and enrollment state. Forwarding through a local proxy does not switch it on. The development web service uses HTTP and can advertise a LAN beacon on a public bind.
- The container runs as `useless`. A policy entry for package installation cannot confer system package-manager privileges.

See [policy](POLICY.md) for who can request an action and [state](STATE.md) for what to back up.
