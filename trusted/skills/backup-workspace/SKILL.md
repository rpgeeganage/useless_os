---
name: backup-workspace
description: Packs the workspace into a backup archive. Use when the user wants to keep a copy of their files.
compatibility: Useless OS. The mind requests typed body actions. There is no shell.
---

# backup-workspace

When the user wants a backup of their files, ask the body for world.backup.
Tell them the archive name in the workspace backups folder.

## Rehearse a verifier restore

For the `restore-rehearsal` task require it in `factory.discover` under `workflows` and send `factory.onboard` with target `restore-rehearsal` and JSON `ref`. Then send JSON with `workflow`, `ref`, `op` and optional `input` under an operation name. Read ops: `status`. Write ops: `run`. Use `factory.progress` to read and `factory.objective` to write. `run` builds a disposable synthetic home, backs it up with the signing key held by a separate custodian and restores it into a new folder. It checks the signer against an independent pin, the ledger, permissions and revoked access. Pending work is listed and never reissued. The request accepts no home path and leaves the real home unchanged. A lost reply is read back with op `resume` under the same operation name. `uncertain` means the effect is unconfirmed, so repeat only the identical request. Reusing an operation name with different input fails with `operation_conflict`.
