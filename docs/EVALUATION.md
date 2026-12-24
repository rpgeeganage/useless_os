# Evaluate Useless OS on your own machine

For real workloads, see [local evaluation](ONLINE_EVAL.md) and [read-only access for an evaluator agent](EVAL_API.md). This guide covers repeatable benchmark cases.

[Home](../README.md) · [Docs](INDEX.md) · [Sample cases](../examples/bench/README.md) · [Recorded results](RELEASE_READINESS.md#live-model)

**Pick the question you want to answer.** You can stop after any step. Keep each run's results so you can see what changes when you switch builds, models or providers.

Run this evaluation independently of the experimental Core release. You can run it before or after publication. When you have a new result, add it to the [verification record](RELEASE_READINESS.md#recording-another-run) under the exact build, profile, and model you tested. The Core release workflow verifies [the packaged artifacts](IMAGE.md#verify-what-was-packaged).

| Question | Where to start | What you need |
| --- | --- | --- |
| Are the inputs and request plan valid? | [Offline checks](#1-check-the-examples-offline) | Python 3.12 and a checkout |
| Can my agent deliver a file that another caller cannot read? | [Device setup](#2-prepare-a-disposable-device), then [one case](#3-run-one-case) | A development host and a working model |
| Which tasks work across the suite? | [Full run](#4-run-the-suite) | The same setup, time and provider quota |
| Did the next build improve? | [Compare runs](#6-compare-runs) | Two sets of saved results |

## 1. Check the examples offline

Use the checkout that contains this guide. From the repository root on macOS or Linux, run the following in a terminal.

```sh
python3 -B examples/bench/client.py --dry-run
python3 -B scripts/bench_eval.py --dry-run
```

The client prints its planned requests. The evaluator validates the [100 cases](../examples/bench/cases.jsonl) and their files. Expect **50 A2A**, **30 ACP** and **20 reserved** `intend` cases. Both commands leave live work `UNRUN`. You can also [check storage across boots](../README.md#try-the-development-host) without a provider.

## 2. Prepare a disposable device

This walkthrough uses the **development profile** on one host. The device listens on loopback. Its resident agent uses an OpenAI-compatible provider you configure. The [restricted bench profile](LIMITS.md#restricted-bench-profile) uses local inference and excludes remote providers. A development run measures the development setup.

> [!IMPORTANT]
> A provider can receive prompts, fixture contents and tool results. Probes and model turns can cost money. Check your spending and rate limits before starting. Use a dedicated test account, synthetic inputs and a fresh home. Older evaluator versions can clear caller workspaces. Use the runner from the same checkout as this guide.

### Terminal A · build and start

Use a current stable Cargo toolchain. Start from the repository root in a new terminal with no inherited provider or passphrase overrides. Keep the printed directory path. It holds private device state and evidence outside your checkout.

```sh
cargo build --locked
umask 077
UOS_RUN=$(mktemp -d "$HOME/useless-eval.XXXXXXXX")
printf 'Evaluation directory  %s\n' "$UOS_RUN"
git rev-parse HEAD > "$UOS_RUN/revision.txt"
git status --short > "$UOS_RUN/worktree.txt"
cp -R trusted "$UOS_RUN/trusted"
target/debug/useless --home "$UOS_RUN/home" --trusted "$UOS_RUN/trusted" init
target/debug/useless --home "$UOS_RUN/home" boot
```

Stop if a command fails. Check that the path is new, initialization succeeded and boot printed a hash. Record that hash. Set a new test passphrase at the hidden prompt and check that authentication is on before starting the listener.

```sh
target/debug/useless --home "$UOS_RUN/home" do secret.ask auth
target/debug/useless --home "$UOS_RUN/home" do auth.enable
target/debug/useless --home "$UOS_RUN/home" do auth.status
```

```sh
target/debug/useless --home "$UOS_RUN/home" web --listen 127.0.0.1:8787
```

Leave this terminal open. If another process uses port 8787, choose an unused loopback port and replace 8787 throughout the remaining steps, including the agent card check.

### Browser · choose the model

1. Sign in at [the local console](http://127.0.0.1:8787) with the test passphrase.
2. In **Device → Provider**, select **Remote**. Enter your provider's base URL, exact model name and key if required. Use the key field. Keep credentials out of commands, screenshots and reports.
3. Select **Save**, then **Probe**. Check the active mode, model and probe result. Resolve any errors using [provider setup](LLM.md#configure-remote). A successful probe establishes connectivity. The host stub alone cannot run a scored evaluation.

### Terminal B · confirm the target

Open a second terminal in the same checkout. At the prompt paste the absolute directory path from Terminal A, without quotes.

```sh
umask 077
printf 'Evaluation directory  '
read -r UOS_RUN
cat "$UOS_RUN/revision.txt" "$UOS_RUN/worktree.txt"
target/debug/useless --home "$UOS_RUN/home" do llm.read
curl -fsS http://127.0.0.1:8787/.well-known/agent-card.json
```

Confirm the provider matches the browser and the agent card loads. Use this terminal for the remaining steps. The local directory and listener must belong to the same device. Here `dev-host` is a label for that machine. Keep your own record of which build actually ran.

## 3. Run one case

The [first handover](../examples/bench/fixtures/handovers-01/handover.txt) asks the agent to find the only open job. The runner enrolls two fresh callers, stages the input, sends the task over A2A, retrieves the output through A2C and checks the second caller's access.

```sh
python3 -B scripts/bench_eval.py --live --case handovers-01 \
  --home "$UOS_RUN/home" --url http://127.0.0.1:8787 --enroll \
  --records "$UOS_RUN/sample.jsonl" --profile development \
  --device dev-host --revision "$(cat "$UOS_RUN/revision.txt")"
```

```sh
cat "$UOS_RUN/sample.jsonl"
cat "$UOS_RUN/sample-workspaces/handovers-01/next.txt"
```

Compare the retrieved file with the handover. The only open job is to **replace the blue USB cable**. Check the case ID, task ID, outcome, isolation and any reported effects. A successful sample should have `outcome` set to `passed` and `isolation` set to `verified`. The summary still lacks the other cases. Use the individual record to judge this trial.

## 4. Run the suite

Use this step when you want the full comparison. The [runner](../scripts/bench_eval.py) attempts 80 scored cases, records 20 exclusions and issues a new caller pair for each scored case. The earlier sample stays separate. The full suite runs that case again and may use multiple model turns per case. The current plan gives each scored case 120 seconds. Those budgets add up to 2 hours 40 minutes, plus setup and other overhead. Actual time and cost depend on the model and provider.

```sh
python3 -B scripts/bench_eval.py --live \
  --home "$UOS_RUN/home" --url http://127.0.0.1:8787 --enroll \
  --records "$UOS_RUN/suite.jsonl" --profile development \
  --device dev-host --revision "$(cat "$UOS_RUN/revision.txt")"
```

The runner saves one record after each completed case. `suite-workspaces/` holds per-case evidence. Keep original attempts, including failures. For a retry use a fresh records name and its matching new scoring directory. Never combine independent runs to fill a gap. A stopped run can leave partial evidence.

## 5. Read the results

You can close the device and summarize the saved file later from the same checkout. Restore `UOS_RUN` in your shell if needed. With `--summary`, the evaluator reads saved records offline. The `--live` flag selects the live reporting rules. This command makes no provider calls.

```sh
python3 -B scripts/bench_eval.py --summary "$UOS_RUN/suite.jsonl" \
  --planned examples/bench/cases.jsonl --live
```

| Check | How to read it |
| --- | --- |
| Coverage | Inspect `complete`, `missing_results` and `defects`. The standard plan should show 80 attempted and 20 excluded. A complete run can still have failed cases. |
| Outcome | Compare first-attempt passes, failures, unknowns and timeouts. Keep retries separate. Open the actual output beside its input and check required facts, missing evidence and any claimed refusal. |
| Caller separation | Look for `verified`. Treat `leak` as a failure. `skipped` and `inconclusive` leave isolation unproven. Investigate any data loss or unauthorized effect before continuing. |
| Attribution | Check run ID, device, build, profile, provider, model and task or session IDs. The CLI can record `observed_revision` as `unavailable`. Keep the boot hash and build record alongside the supplied revision label. |
| Scoring | `measured_pass` describes the measured outcomes. `live_eligible` also checks the full plan, consistent identity, evidence source and verified isolation. `passed_run` requires both. |
| Human help | `intervention=unmeasured` means help was not tracked. Record assistance separately. An observed intervention prevents a live pass. |

The summary command can exit successfully even when `passed_run` is false. Inspect the result fields. A single case can succeed while the full plan remains incomplete.

For ordering cases, the scorer accepts either the event descriptions in the expected order or the complete source lines in timestamp order. A full line must match the original input, including its timestamp and device label. Keep the scorer revision with the result when comparing these cases with earlier runs.

### If a run goes wrong

| Symptom | Check next |
| --- | --- |
| `UNRUN` or refusal | Check the home, active provider, credentials, URL and output paths. Existing records and scoring paths are protected. |
| HTTP 401 or failed isolation probe | Check authentication and the two identities. A failed connection or invalid token cannot establish isolation. |
| HTTP 429 or repeated task failures | Pause the trial, keep the partial records and inspect provider rate limits. Separate service failures from wrong diagnoses. |
| Missing or incorrect report | Compare the task state, retrieved file and source evidence. Keep the failure reason and any scorer mismatch with the revision that produced it. |

## 6. Compare runs

Keep a short private record with each run. Change one thing at a time where possible. Compare the same case IDs, prompts, scoring rules and device conditions. If the scorer changed, label that change separately. Show new passes and regressions alongside totals.

| Record | Baseline | Next run |
| --- | --- | --- |
| Date, commit, local changes and boot hash | | |
| Device, profile, model, provider and plan revision | | |
| Attempted, passed, failed, unknown, excluded | | |
| Timeouts, rate limits and task errors | | |
| Isolation failures, data loss and unexpected effects | | |
| Median and p95 duration, interventions and cost if known | | |
| Cases improved, regressed or still uncertain | | |

Stop the foreground listener with Ctrl+C in Terminal A. Follow [the shutdown guide](GUIDE.md#11-stop-and-reset) for the resident owner. The home and trusted copy contain private material. Keep them private and share only reviewed, redacted results.

[Earlier observations](RELEASE_READINESS.md#live-model) · [Human pilot](PILOT.md) · [Hardware checks](TEST.md#3-what-host-tests-do-not-prove) · [Soak planning](TEST.md#soak-monitor)
