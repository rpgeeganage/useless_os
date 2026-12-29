---
name: evaluation
description: Read scoped Useless OS evaluation reports and resume event extraction with a separate evaluator credential.
---

# Read evaluation evidence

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
