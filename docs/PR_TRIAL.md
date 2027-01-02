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

Record one row per ticket and arm: `ci`, `review` or `private`. Results are `pass`, `flag` or `unrun`. Build failures, missing observations and declined cases are `unrun`. A declined case counts as `unrun` for the private check even if an imported result says `pass` or `flag`. Use the freeze digest on every run row.

## Adjudication

A confirmed defect needs a later repair that resolves the observed behaviour. A revert alone is not corroboration. Unknown labels stay unknown. Unrun never counts as success.

## Adverse outcomes

Keep incomplete studies, missed screens, false alerts, declined authorship, unrun arms and unknown labels in the report. Do not project synthetic precision onto a real team's pull requests.

## Second reviewer

Compare an independently captured `review` arm with CI and private acceptance on the same adjudicated IDs:

```sh
python3 -B scripts/pr_trial.py reviewer ROSTER CASES LABELS RUNS --freeze-file FREEZE --costs COSTS --evidence synthetic
```

`COSTS` is optional. Each row has `id`, `cost_micros` and `seconds`, and either measurement may be null. The total review cost stays null when any compared review has no price. Declare `--evidence` as `synthetic` or `field`; reports are `unspecified` otherwise. Keep synthetic and field reports apart.

The report shows unique catches for each arm, overlapping catches, misses shared by all arms, additional false alarms, cases that could not be reviewed and incomplete deterministic checks, with their denominators. Only independently adjudicated labels count. A reviewer vote can add a flag but cannot clear a failed CI or private check. The report always leaves `enable_reviewer` false and `decision` null.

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

## Isolated replay

Keep replay execution opt-in. The default is a dry plan. Do not run candidate code on the host.

```sh
python3 -B scripts/trial_replay.py --dry-run
```

A live lab run needs a reviewed disposable environment, a preloaded image and no host mounts. Record unavailable isolation, teardown, truncation or timeout as `unrun`. Expected answers stay with the evaluator.

## One synthetic ticket

This walkthrough uses the public refund example as training only. It needs no factory install and no model. A one-ticket score is `incomplete`. Repeat the same steps for 50 tickets before treating the screen as complete. None of these examples is a real trial observation.

1. Write one roster row with opaque IDs and a ticket that does not name the later fix.
2. Run `blind` and give the author only the ID and ticket.
3. Freeze the private refund pairs `50 -8` → `42` and `-7 -3` → `-10`.
4. Record the public suite as `ci=pass`. The scripted middle fix prints `58` and `10`, so `private=flag`.
5. Record the optional reviewer arm separately. Compare reviewer and private results only where both ran.
6. After freeze, an independent adjudicator labels the ticket. Keep reasons private. Redact repo markers from caller views.
7. Score through the CLI. Keep `unrun` rows. A changed freeze file must fail scoring.
8. Run the paired command on a separate prospective file. Historical replay leaves `secrecy_effect` null.

Redact expected answers, freeze paths and later-fix text from any packet the author or coding agent can read.

## Run a blinded study

Agents use the [`study` task](FACTORY_HOWTOS.md#run-a-blinded-study). Every op takes `study`. The author calls `blind` and then `freeze` with `cases`, and sees only ticket IDs and text. The replayer calls `replay` with `digest` and reads `replay-status`. Only the fixed synthetic refund control runs; other replays stay unrun. The scorer calls `score` with `digest` and receives aggregates. `field_validation` is always false and a historical study stays pending.

Read ops: `status`, `replay-status`. Write ops: `blind`, `freeze`, `replay`, `score`. The operator record holds `evidence`, `roster` and `replays`. Frozen cases are sealed apart from the blinded projection. Labels and remaining arm runs are stored per study in `factory/native-remote/study/<ref>.json`.

## Compare recorded results and costs

Agents use the [`comparison` task](FACTORY_HOWTOS.md#compare-recorded-results-and-costs). Choose `reviewer`, `agents` or `pilot` with no input. The device scores the stored records once and returns `sample`, `denominator`, `uncertainty` and aggregate counts. Identifiers are removed and a missing cost stays null. No result enables a model or overrides a failed check.

Read ops: `reviewer`, `agents`, `pilot`. Write ops: none. The operator record holds any of `reviewer`, `agents` and `pilot` under role `analyst`.
