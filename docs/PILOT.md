# Five-developer pilot

This page is a short guide for a hardware developer with one bench. It does not recruit anyone, collect telemetry, open a checkout, or invent feedback. People and business decisions belong to the founder.

Keep data on the participant's device by default. The current license remains the non-commercial [LICENSE](../LICENSE). Any commercial proposal is a separate owner decision. This page adds no new terms.

## Prerequisites

- One bench the participant already uses
- A disposable Useless OS home, or a spare device that may be wiped
- The current working tree or a named image. Record which one
- No factory passphrase. Enroll locally with `secret.ask auth` and `auth.enable` if the listener requires authentication
- The sample fixtures in `examples/bench/` when those files exist

If the bench profile, fixtures, or demo client are missing, stop and record UNRUN. Do not substitute a development stub echo for a bench investigation.

## Sample case

1. Stage the failed-run log on the device through an allowed action.
2. Ask the resident agent why that test failed.
3. Retrieve the report file the body actually wrote.
4. Compare the report with the log. A model sentence is not the result.

The expected report names evidence from the log, the unresolved cause when the log is incomplete, and an explicit uncertainty statement when evidence is missing.

A dry run of the reference client, when present:

```sh
python3 examples/bench/client.py --dry-run
```

That command does not prove a live model result.

## Verification

- Confirm the report path exists and matches the staged case
- Confirm a second caller cannot read the first caller's report
- Confirm denied actions left no archive, copy, move, download, browser, or removable-disk effect
- Keep the raw log on the participant device

## Stopping

Stop the example by ending the owner process for that disposable home. Do not reboot a shared bench, change its network, or delete unrelated data.

## Sanitized export

If the participant chooses to share a result, export only:

- anonymous participant ID
- case ID
- whether the report file existed
- timings
- failure notes with secrets, paths, and customer names removed

Do not upload logs automatically.

## Removal of disposable state

Stop leftover processes. Delete the disposable home. Leave the participant's original bench files untouched.

## Observation table

Every result cell starts empty or UNRUN. Ask each participant what they would use without this device.

| Anonymous participant ID | First report time | Manual baseline | Minutes saved | Repeat days | Failures | Support minutes | Paid pilot decision | What they would use without this device | Contradictory evidence |
|---|---|---|---|---|---|---|---|---|---|
| | UNRUN | | | | | | | | |
| | UNRUN | | | | | | | | |
| | UNRUN | | | | | | | | |
| | UNRUN | | | | | | | | |
| | UNRUN | | | | | | | | |

Keep unobserved outcomes blank.

## Continue, revise, or stop

From the founder checks:

- **Continue** when teams repeat a useful job and can demonstrate value.
- **Revise** when they depend on the author’s help.
- **Stop** a feature when teams consistently choose their earlier method.

Record contradictory evidence in the table. Simulation cannot establish demand. No outreach has been sent. No participant result has been recorded.
