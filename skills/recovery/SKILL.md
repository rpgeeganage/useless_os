---
name: recovery
description: Reconnect a Useless OS profile after interruption or restart while preserving the device, workspace and credentials.
---

# Recover access without resetting state

1. Confirm the original endpoint, profile, image revision and paired volume names from the installation record. A missing container with existing volumes requires operator review. Never create a fresh home over that pair.
2. If a matching managed container is stopped, verify its image, loopback bind and both mounts with the operator. With restart authorization, start only that same container using `docker start useless-scout` for the example profile.
3. Repeat [connection](../connection/SKILL.md) with the same profile and URL. Omit `--probe` for a check without workspace writes. If persistence matters, read back a known previously saved file and compare its expected contents.
4. For a missing profile, changed identity, unsafe permissions or revoked access, stop. Have the operator verify the original private backup or revoke and explicitly authorize a fresh pairing. Never guess which computer is correct.

For state damage use [backup and restore](../../docs/STATE.md#backup-and-restore). Preserve the original disk and trusted inputs for investigation.

## Verifier recovery

For an interrupted private check reconnect by original caller and job name as described in [private verification](../../docs/PR_VERIFICATION.md#paired-or-resident-agent). For operator recovery follow the [restore rehearsal](../../docs/VERIFIER_HOST.md#restore-rehearsal) on a disposable home. Preserve the ledger, signer pin and revoked identities. Never replay an uncertain external operation.

## Recovery and incident status

Send `factory.progress` with text `recovery` for an operation to read `operation`, `generation`, `effects`, `blockers` and `readback_required`. `effects` is `settled`, `pending` or `unknown`. Never replay an unknown effect. Send `factory.progress` with text `incident` for a program to read this caller's incident delivery. Only `delivered` counts as received. Paired clients use `python3 -B -m examples.factory.program recovery OPERATION` and `python3 -B -m examples.factory.program incident PROGRAM`.

## Rehearse recovery end to end

Use the `recovery-rehearsal` task with actions `factory.discover`, `factory.onboard`, `factory.progress`, `factory.objective` through `python3 -B -m examples.factory.native`. `run` drives the scripted repair, refused premature release, observed merge, unhealthy canary, rollback and incident readback in a disposable folder. Every stage is marked simulated. Owner actions are listed and never performed by the agent.

Read ops: `status`. Write ops: `run`. A lost reply is read back with op `resume` under the same operation name. `uncertain` means the effect is unconfirmed, so repeat only the identical request. Reusing an operation name with different input fails with `operation_conflict`. See the [how-to](../../docs/FACTORY_HOWTOS.md#rehearse-recovery-end-to-end).

## Rehearse a verifier restore

Use the `restore-rehearsal` task with actions `factory.discover`, `factory.onboard`, `factory.progress`, `factory.objective` through `python3 -B -m examples.factory.native`. `run` builds a disposable synthetic home, backs it up with the signing key held by a separate custodian and restores it into a new folder. It checks the signer against an independent pin, the ledger, permissions and revoked access. Pending work is listed and never reissued. The request accepts no home path and leaves the real home unchanged.

Read ops: `status`. Write ops: `run`. A lost reply is read back with op `resume` under the same operation name. `uncertain` means the effect is unconfirmed, so repeat only the identical request. Reusing an operation name with different input fails with `operation_conflict`. See the [how-to](../../docs/FACTORY_HOWTOS.md#rehearse-a-verifier-restore).
