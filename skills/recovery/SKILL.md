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
