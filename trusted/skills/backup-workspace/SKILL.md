---
name: backup-workspace
description: Create a requested workspace backup or rehearse verifier restore in a disposable synthetic home.
compatibility: Useless OS. The mind requests typed body actions. There is no shell.
---

# backup-workspace

For `restore-rehearsal`, skip `world.backup` and follow the rehearsal below. Never select a real home or move real keys.

When the user wants a backup of their files, ask the body for world.backup.
Tell them the archive name in the workspace backups folder.

## Rehearse a verifier restore

For the `restore-rehearsal` task require it in `factory.discover` under `workflows` and send `factory.onboard` with target `restore-rehearsal` and only `{"ref":"<approved-ref>"}` as JSON text. Check the returned task, reference, role, `ready=true`, empty blockers and `submitted=false`. Stop for access-only requests. For permitted work send JSON with `workflow`, `ref`, `op` and optional `input` under an operation name. Read ops: `status`. Write ops: `run`. Use `factory.progress` to read and `factory.objective` to write. `run` builds a disposable synthetic home, backs it up with the signing key held by a separate custodian and restores it into a new folder. It checks the signer against an independent pin, the ledger, permissions and revoked access. Pending work is listed and never reissued. The request accepts no home path and leaves the real home unchanged. After a lost write reply, read `factory.progress` with op `resume` under the original name, caller and reference. Stop on `uncertain` and reconcile before any retry. Reusing an operation name with different input fails with `operation_conflict`.
