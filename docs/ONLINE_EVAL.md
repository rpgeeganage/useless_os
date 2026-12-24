# Did the agent deliver?

[Home](../README.md) · [Docs](INDEX.md) · [CLI](CLI.md) · [Evaluate a model on sample cases](EVALUATION.md)

An agent can finish an A2A request and leave the expected report empty. **Online evaluation** records what happened during real use, including the result of the [existing file check](HOW_IT_WORKS.md#check-the-report). You can find those mismatches without exporting the conversation.

Collection is **off by default**. It runs locally on the computer that handles the work. The operator controls sampling, retention, labels and export. No evaluation command uploads data or calls a model.

[Delegate read-only access to another agent](EVAL_API.md) with a separate evaluator token. The operator can scope it to a single enrollment or the whole device and choose whether to allow event exports and approved cases.

## Try it without a model

From the repository root, create a temporary home with its own signing inputs. The examples use the host stub. Keep the same terminal open for the next three blocks.

```sh
cargo build --locked
DEMO=$(mktemp -d)
cp -R trusted "$DEMO/inputs"
useless_demo() {
    target/debug/useless --home "$DEMO/home" "$@"
}
useless_demo --trusted "$DEMO/inputs" init
useless_demo boot
useless_demo eval status
useless_demo eval enable
```

Ask for a file that doesn't exist. Expect the read to fail. The gate can admit the request even when the file handler rejects it.

```sh
useless_demo do file.read absent.txt || echo "The demo read was rejected"
useless_demo eval failures
useless_demo eval report --since 1h
```

Look for `gate: admitted`, `outcome: denied` and `reason: read_rejected` in the failure. That category covers several file errors. Preview the synthetic check, then approve it if it makes sense to keep it.

```sh
EVENT=$(useless_demo eval failures | python3 -c 'import json,sys; print(json.load(sys.stdin)[0]["id"])')
useless_demo eval review "$EVENT"
```

```sh
useless_demo eval approve "$EVENT"
useless_demo eval cases
useless_demo eval replay "$EVENT"
useless_demo eval export --format jsonl --output "$DEMO/events.jsonl"
useless_demo eval disable
```

The replay should show `passed` as `true`. It checks the file reader against a missing file and then a present one, both inside a temporary directory. The demo leaves the disposable home, signing inputs and export under `$DEMO`. Treat that directory as private.

## Collect a sample on your computer

Use an updated binary for the owner and any long-running servers that handle the work. Point every command at the same booted home. For an installed device with the default home, run the following commands around your usual workload.

```sh
useless eval enable --sample-percent 10 --retention-days 14
useless eval status
```

After some work has finished, inspect the sample.

```sh
useless eval report --since 7d
useless eval failures --since 24h
useless eval export --since 7d --format jsonl --output weekly-events.jsonl
useless eval disable
```

- The first `enable` defaults to 100% of eligible work and 30 days of retention. Later calls preserve any omitted settings. The allowed ranges are 1–100% and 1–365 days.
- Sampling uses a stable, home-specific trace identifier. An A2A task and its tool calls share a sampling decision while settings are unchanged. A direct `do` request gets its own trace. Counts describe the captured sample. There is no extrapolation.
- `--since` accepts a positive integer followed by `s`, `m`, `h` or `d`. It uses the event's completion time. Omit it to see all retained events.
- `disable` stops new collection and cancels pending writes. Existing grants retain access to unexpired evidence. Use `eval revoke NAME` to end access. Expired rows are removed on the next captured write or local evaluation command, including before a retention increase. Remote reads filter expired rows without deleting them. There is no background cleanup while the computer is idle. Approved cases and exported files have separate lifetimes.

## Read a report

Start with `by_kind.task`. Each recorded A2A task contributes one terminal event. A cached retry adds no second task. The nested tool calls contribute separate `action` events. Other agent turns have their own `turn` group. A boot can also produce an internal `self.read` action.

| Question | Field | Interpretation |
| --- | --- | --- |
| Did the request return normally? | `outcomes.completed` | The operation completed. This alone says nothing about the file. |
| Did the output pass its available checks? | `verified` | Number of events with a positive A2A file check. The strength of the check depends on the task. |
| Did a finished task fail its check? | `completed_without_passing_check` | Completed tasks with an explicit negative result. Start here when investigating false success. |
| How many checks failed overall? | `verification_failed` | Includes failed requests with a checked deliverable. |
| What couldn't be graded? | `unmeasured` | Includes tasks with no recognized output path, ordinary turns and individual actions. |
| Where did work stop? | `gate`, `reasons` and `by_action` | Separate admission, capacity, rights and approval decisions from handler outcomes. |
| What changed between configurations? | `by_model`, `by_bundle` and `by_origin` | Compare similar work and sample sizes. A configuration tag alone cannot explain a change. |
| How long did it take? | `latency_ms` | Median and 95th percentile by event kind. A task can include several action timings. |

For example, if eight tasks completed, five passed a check, one failed it and two had no declared file, the measured pass rate is **5/6**, with **6/8** tasks checked. Report both numbers. For a controlled comparison, use the [benchmark guide](EVALUATION.md).

`eval failures` lists events that deserve review. These include denials, pending approvals, unknown outcomes, failed checks, reported corrections and failed recoveries. A correctly enforced denial can be the desired behavior.

## Add a human label

Use an event's `id` from `failures` or `export`. The following example uses the demo's `EVENT` variable. Set labels only when you know what happened.

```sh
useless_demo eval mark "$EVENT" --intervention yes --correction no --recovery succeeded
```

An intervention means a person stepped in. A correction means a person corrected the agent's result. Both accept `yes` or `no`. Recovery accepts `none`, `succeeded` or `failed`. Omitted labels retain their previous values. Missing labels stay unmeasured. A successful boot records whether it recovered a previous generation automatically. Boot recovery cannot be overwritten by a label.

## Turn a failure into a regression check

1. Run `useless eval failures` and choose an event with `replayable` set to `true`.
2. Run `useless eval review EVENT_ID`. Inspect the generated inputs, failing example and passing example. The failure category selects a fixed synthetic fixture.
3. Run `useless eval approve EVENT_ID` to keep it. The case ID equals the event ID. Repeating approval keeps one case. This command is separate from package approval.
4. Run `useless eval cases` to find approved IDs, then `useless eval replay CASE_ID` on the version you want to check. A failed check returns a nonzero exit status.

Supported A2A cases cover missing, stale and empty files, missing required fields and incorrect facts. They exercise the real [job verifier](../src/job.rs) on a synthetic log and report. Rejected reads exercise the [confined file reader](../src/paths.rs). Other failures remain visible for manual investigation.

For a report case you can also supply a candidate answer to the synthetic prompt. Set `CASE_ID` to the ID of an approved report case first.

```sh
printf '%s\n' 'unresolved cause: disk full while saving' |
    useless eval replay "$CASE_ID" --candidate-stdin
```

The candidate must be UTF-8 and at most 64 KiB. Replay writes it only inside a disposable home. The result includes `candidate_verified`. A passing replay establishes that this version rejects the bad fixture and accepts the good one, plus the candidate if supplied. It **doesn't establish that the original agent learned to solve the task**. Replay never runs the original prompt, a shell command or a production action.

## Export and privacy

`useless eval export --format jsonl` writes one schema 1 JSON object per line to stdout. An empty sample produces zero bytes. Use `--output PATH` for a new private file. An existing path is refused. Review the sample before explicitly importing it into an external evaluation system. When importing multiple overlapping exports, upsert by `id` to include revised labels.

| Fields | Contents |
| --- | --- |
| `schema`, `id`, `trace`, `utc`, `sample_percent` | Schema version, random event ID, opaque correlation tag, UTC Unix seconds at completion and sampling percentage |
| `runtime_version`, `bundle`, `mode`, `model` | Package version and configured inference context when available. Bundle and model tags are scoped to this home. A configured model does not prove inference ran. |
| `kind`, `origin`, `action`, `gate`, `outcome`, `reason` | Event type, request route, built-in action or `other`, admission decision when available, result and bounded reason category |
| `expected`, `delivered`, `verified` | Whether A2A recognized a deliverable, whether the check found a current file and whether it passed. Unmeasured values are `null`. |
| `duration_ms`, `process_cpu_us` | Elapsed time and local process CPU delta on supported hosts. CPU can include concurrent work and exclude separate processes. It cannot measure provider cost or token usage. |
| `intervention`, `correction`, `recovery` | Operator labels and recorded boot recovery |

The [collector](../src/eval/capture.rs) excludes prompts, response bodies, file contents, paths, credentials, raw errors, caller names and original request IDs. Metadata such as action names, timing and repeated tags can still reveal usage patterns. Keep `evaluation.sqlite3`, its side files and backups private. The store is separate from the [existing device records](STATE.md), which can contain sensitive text and have their own retention rules.

Capture starts when enabled. It doesn't backfill logs, observe guest runtimes or include requests rejected before the instrumented paths. A crash can leave a task without a terminal event. A busy or unavailable store can drop observations with a generic warning while the underlying operation continues. Use the device's receipts and audit records for a specific incident.
