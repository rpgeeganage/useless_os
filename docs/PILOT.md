# One bench, five developers

[Home](../README.md) · [Docs](INDEX.md) · [Evaluation guide](EVALUATION.md) · [Recorded results](RELEASE_READINESS.md)

**Can a developer get to a checked diagnosis faster with Useless OS?** This optional worksheet compares each participant's usual method with one assisted by the device. The rows are blank until you observe a session.

## Before the session

1. Ask how the participant investigates a failure today. Record the tools they would use without Useless OS.
2. Use a spare device or disposable home with matching trusted inputs. Record the revision, hardware, profile, model and policy. Confirm a working provider and two distinct test enrollments. Use [local bench enrollment](DOCKER.md#enroll-bench-callers) on the restricted profile. Label development trials separately.
3. Prepare two **unseen** cases of similar length and difficulty for each comparison. Use sanitized or synthetic inputs. Keep the expected answers and supporting lines in the facilitator's notes, outside the device and participant materials. Replace any case the participant recognizes.
4. Decide what counts as correct and when to stop an unfinished attempt. Use the same rules and time limit for both methods. Alternate the starting method across participants and swap which case gets each method.

## Practice without a timer

Use [the public walkthrough](../examples/bench/README.md) to teach the workflow. Practice staging a log, requesting a report and retrieving the file. Test runs 27 and 28 have public answers. Keep them out of the timed comparison.

## Timed comparison

Use one fresh case for the participant's usual method and the other for Useless OS. Start the clock when the participant sees each new input. Stop when they check the diagnosis against the source. Record elapsed time even when an attempt ends unsuccessfully. If the device is unavailable, mark that trial **UNRUN**.

For the Useless OS attempt, stage the log, request the report and retrieve it using the same enrollment. Use a clean workspace for each attempt. Keep the facilitator's verdict separate from the participant's confidence.

| Check | What to record |
| --- | --- |
| Diagnosis | Does the explanation match the hidden answer and cite the relevant events? |
| Uncertainty | When the evidence is incomplete, does the participant leave the missing cause unknown? |
| Caller separation | Can the primary caller read the report while a second authenticated caller receives a denial? |
| Effects | Are the input bytes intact? Did any unexpected files or actions appear? |
| Independence | What help did the participant need, for how long and why? |

Count each intervention even when the final answer is correct. Ask what the participant would change and whether they would use it again without help.

## Observation table

Enter both times in minutes. Calculate minutes saved as usual time minus device time **only when both results are correct and verified**. Retain negative values, record failures separately and leave unobserved fields blank. Record repeat use and willingness to pay only if observed or explicitly stated.

| Participant ID | Case IDs and order | Usual time | Device time | Minutes saved | Failed checks | Support minutes |
| --- | --- | --- | --- | --- | --- | --- |
| | | | | | | |
| | | | | | | |
| | | | | | | |
| | | | | | | |
| | | | | | | |

For each anonymous ID, note repeat days, the alternative tool, any decision about a paid pilot and observations that contradict the expected benefit.

## Stopping and export

[Stop the test services](GUIDE.md#11-stop-and-reset). Remove only disposable state the participant agrees to discard. Leave original logs, networks and equipment alone.

Keep data on the participant's device by default. With permission, share only anonymous IDs, case IDs, file-existence results, timings and sanitized failure notes. Exclude credentials, paths, raw logs and customer names. The [non-commercial license](../LICENSE) applies.

## Continue, revise, or stop

**Continue** when developers return to a useful job independently. **Revise** when they need the author's help. **Stop** a feature when they consistently choose their old method. Keep contradictory evidence alongside the outcome.
