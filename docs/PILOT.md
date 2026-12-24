# One bench, five developers

[Useless OS](../README.md) · [Docs](INDEX.md) · [Run 27](../examples/bench/README.md) · [Evidence](RELEASE_READINESS.md)

**Can a developer get a trustworthy explanation of a failed run faster than they can today?** Give each participant the same starting point and let them decide whether the result is useful. This is a pilot worksheet. The observation table is empty. The five-developer pilot is optional and can be run later.

## Before the session

1. Ask how they investigate a failure now. Time that method on a comparable case and record what they would use without this device.
2. Use a spare device or a disposable home and matching trusted inputs. Record the revision, hardware, profile, model and policy. Keep the participant's normal bench intact.
3. Walk through the [offline cases](../examples/bench/README.md#try-it-offline). Confirm that the operator has a ready provider permitted by the profile and two distinct test enrollments for any live trial.
4. Follow [local bench enrollment](DOCKER.md#enroll-bench-callers) for a restricted device. If the intended setup is unavailable, record the live trial as **UNRUN**. Label development demonstrations separately.

## Sample case

Start the clock when the participant sees [the failed run](../examples/bench/run-27.log). Stage the log, request a report and retrieve the actual file with the same caller. Stop the clock when the participant checks the answer against the log.

| Look for | Evidence |
| --- | --- |
| Correct diagnosis | The camera recovered before the disk filled. The report cites both events. |
| Honest uncertainty | On [run 28](../examples/bench/missing-28.log), the report leaves the cause unknown. |
| Caller separation | A second authenticated caller cannot read the first report. |
| No unexpected changes | Compare files before and after. Check denied operations for leftover effects. |
| Independence | Record each intervention, its duration and why it was needed. |

If the participant needs help to finish, count the intervention even when the report is correct. Ask what they would change and whether they would use it again without help.

## Stopping and export

Stop the test services using the [operator guide](GUIDE.md#11-stop-and-reset). Remove only disposable state that the participant agrees to discard. Leave the original logs, network and hardware alone.

Keep data on the participant's device by default. With permission, share only an anonymous ID, case ID, file-existence result, timings and sanitized failure notes. Exclude credentials, paths, raw logs and customer names. The [non-commercial license](../LICENSE) still applies.

## Observation table

Record minutes saved as manual time minus time to a verified report. Keep negative values. Leave unobserved outcomes blank.

| Anonymous participant ID | First report time | Manual baseline | Minutes saved | Repeat days | Failures | Support minutes | Paid pilot decision | What they would use without this device | Contradictory evidence |
|---|---|---|---|---|---|---|---|---|---|
| | OPTIONAL | | | | | | | | |
| | OPTIONAL | | | | | | | | |
| | OPTIONAL | | | | | | | | |
| | OPTIONAL | | | | | | | | |
| | OPTIONAL | | | | | | | | |

## Continue, revise, or stop

**Continue** when developers return to a useful job independently. **Revise** when they need the author's help. **Stop** a feature when they consistently choose their old method. Keep contradictory evidence alongside the outcome.
