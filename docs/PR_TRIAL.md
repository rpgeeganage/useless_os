# Pull-request trial worksheet

This worksheet rehearses a historical hidden-case study with synthetic files. Examples here are synthetic. They are not field observations. A numerical screen result grants no permission to start P0.

Keep roster, cases, labels, runs and freeze files private. Blind output contains only ticket IDs and ticket text.

## Order

1. Write the roster from contemporaneous tickets.
2. Blind the roster for the case author.
3. Author one case row per ticket, including declines.
4. Freeze the cases before anyone reads labels or later fixes.
5. Capture CI, optional review and private run rows against the freeze digest.
6. Adjudicate labels independently.
7. Score once. Record adverse outcomes. Do not drop rows.

## Commands

```sh
python3 -B scripts/pr_trial.py blind ROSTER
python3 -B scripts/pr_trial.py freeze ROSTER CASES --out FREEZE
python3 -B scripts/pr_trial.py score ROSTER CASES LABELS RUNS --freeze-file FREEZE
python3 -B scripts/pr_trial.py paired PAIRED
```

`freeze` creates `FREEZE` only when that path does not already exist. Scoring recomputes the digest. A changed case file fails scoring.

## Identities

| Role | Sees | Keeps private |
| --- | --- | --- |
| Custodian | Roster revisions and original CI evidence | Base, head, later fix |
| Case author | Blind ID and ticket | Cases until freeze |
| Runner | Frozen cases and pinned revisions | Expected answers stay with the evaluator |
| Adjudicator | Labels and corroboration | Reasons |
| Scorer | Aggregate JSON | Case content |

## External run capture

Record one row per ticket and arm: `ci`, `review` or `private`. Results are `pass`, `flag` or `unrun`. Build failures, missing observations and declined cases are `unrun`. Use the freeze digest on every run row.

## Adjudication

A confirmed defect needs a later repair that resolves the observed behaviour. A revert alone is not corroboration. Unknown labels stay unknown. Unrun never counts as success.

## Adverse outcomes

Keep incomplete studies, missed screens, false alerts, declined authorship, unrun arms and unknown labels in the report. Do not project synthetic precision onto a real team's pull requests.

## Deletion owner

The custodian deletes private roster, case, freeze and run files after the owner records the study decision. Record the deletion date with the private evidence location.

## Interview sheet

Ask two teams, without treating interest as a commitment:

- Describe a recent change that stayed green and was later wrong.
- What did that cost to discover?
- Who could author a hidden case?
- What data can leave the environment?
- Would the team run a time-limited advisory trial?

Log commitments separately from interest. This worksheet does not authorize outreach.
