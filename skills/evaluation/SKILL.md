---
name: evaluation
description: Read evaluation reports, resume event extraction, run blinded study controls or compare recorded reviewer, agent and pilot outcomes and costs.
---

# Read evaluation evidence

For a study or comparison, use [workflow readiness](../factory-preflight/SKILL.md#typed-workflows) under the approved role. Skip event export and evaluator setup. Only the synthetic control can run a replay.

For your own work add `--evaluation` to [connect](../connection/SKILL.md). This requests self read and export only. For an existing reviewer with only `UOS_EVAL_TOKEN` use `--from-env --url "$UOS_URL"` on each command and skip caller setup. Check `permissions` and `enabled` first. Do not enable collection or widen a grant yourself.

```sh
python3 -B scripts/agent_setup.py status --profile scout
python3 -B scripts/agent_setup.py report --profile scout --since 24h
python3 -B scripts/agent_setup.py events --profile scout
```

Use `events` only with `eval.export` and private storage. Save each page by device and event ID before advancing `next_cursor`. Pass that value with `--cursor "$CURSOR"`. Continue while `has_more` and keep the final cursor for the next authorized read. Never put event data in public logs. Review [retention, pagination and token rotation](../../docs/EVAL_API.md#resume-an-extraction).

Report the window, scope, sampling and observed count. Zero events proves nothing about quality. Distinguish a completed request from a verified result using [the report guide](../../docs/ONLINE_EVAL.md#read-a-report).

## Supplied evaluation records

When asked to compare runs, follow [offline reviews](../../docs/PR_VERIFICATION.md#offline-reviews) or the [blinded trial worksheet](../../docs/PR_TRIAL.md). Use only approved records and comparable tasks. Report missing evidence and prices explicitly. Do not call providers, infer customer adoption from a fixture or export private cases.

## Run a blinded study

Use the `study` task with actions `factory.discover`, `factory.onboard`, `factory.progress`, `factory.objective` through `python3 -B -m examples.factory.native`. Every op takes `study`. The author calls `blind` and then `freeze` with `cases`, and sees only ticket IDs and text. The replayer calls `replay` with `digest` and reads `replay-status`. Only the fixed synthetic refund control runs; other replays stay unrun. The scorer calls `score` with `digest` and receives aggregates. `field_validation` is always false and a historical study stays pending.

Read ops: `status`, `replay-status`. Write ops: `blind`, `freeze`, `replay`, `score`. After a lost write reply, use `resume` under the original name, caller and reference. Stop on `uncertain` and reconcile before any retry. Reusing an operation name with different input fails with `operation_conflict`. See the [how-to](../../docs/FACTORY_HOWTOS.md#run-a-blinded-study).

## Compare recorded results and costs

Use the `comparison` task with actions `factory.discover`, `factory.onboard`, `factory.progress` through `python3 -B -m examples.factory.native`. Choose `reviewer`, `agents` or `pilot` with no input. The device scores the stored records once and returns `sample`, `denominator`, `uncertainty` and aggregate counts. Identifiers are removed and a missing cost stays null. No result enables a model or overrides a failed check.

Read ops: `reviewer`, `agents`, `pilot`. Write ops: none. This task is read-only. Repeat the same request after a disconnect. See the [how-to](../../docs/FACTORY_HOWTOS.md#compare-recorded-results-and-costs).
