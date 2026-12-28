# Local PR verification

Use this path only on a disposable device home. Fixture mode uses a fake runtime and is not a live engine run. Real-engine mode requires a working container daemon and must stop if that engine is missing.

## Setup

1. Build the device binary and the offline receipt checker.
2. Keep private archives and the check definition under the operator home.
3. Run the harness in fixture mode.

```sh
python3 -B scripts/verification_smoke.py --fixture
```

## Skipped tests

The automated fixture checks for this harness are currently skipped, so CI does not run them:

- `uos_v16_fixture_harness_and_protocol_reject_private_markers` in `tests/runtime.rs`
- `test_uos_v16_fixture_harness_accepts_42_and_rejects_50_58_and_tamper` in `tests/test_verification_smoke.py`

The harness's fake engine waits only 0.4 seconds for an archive upload, and the expected passing check has intermittently failed on CI. The skipped Rust test also covered the missing-engine check, which `test_uos_v16_real_mode_reports_a_missing_engine` still runs. Re-enable both tests once the fake engine reliably receives the full upload.

## Field

Invoke real-engine mode only when the operator has prepared the local daemon, image and archives. A missing engine is reported as unavailable. Do not treat a fixture result as field evidence.

```sh
python3 -B scripts/verification_smoke.py --real
```

The public job view shows identity, lifecycle, verified state, cleanup and the next action. Case inputs, expected values and raw output stay off that view.

## Cleanup

The harness deletes its temporary home. Operator receipts and review records stay in the device home until the operator removes them. A signed failure is not a publishable patch.

## Operator-only evidence export

Export the private receipt and review record from the operator home after the job finishes. Pin the public key independently. A tampered receipt fails the offline checker.

```sh
python3 -B examples/factory/submit.py --help
```

## Advisory pull request checks

The default command is an offline dry run. It sends no request and needs no credential.

```sh
python3 -B examples/factory/pr_check.py --config operator.json
```

Reporting stays off unless `--report` is set with a private credential file, an independently pinned verifier key and a reviewed API contract. The adapter may read one pull request and its check runs, and may create one check run. It cannot push, merge or change branch protection. The check is advisory and is not a required merge check. Disable reporting by omitting `--report`. Expired credentials, rate limits, redirects and ambiguous check lists stop the attempt.

## First private result

Start from the local refund rehearsal, then point the same operator home at one simulated private pull request. Initial trust is the operator credential and the pinned verifier key. Keep archives, receipts and the credential in private directories owned by the isolated account. The dry-run command needs no credential and sends no external request.

A failed revision and a later passing revision keep distinct receipts. A delayed result stays pending until the original job is read again. Restart reuses the saved journal. A changed base invalidates the old decision and needs a fresh run. Retry only the original job name. Private diagnosis stays in the operator home.

This path accepts one private same-repository branch. Record authoring time separately. Unsupported dependencies stay blocked. Recovery is to disable reporting and inspect the saved receipt. The escalation owner is the repository operator.

## Pilot usage and cost

Summarize de-identified local pilot records with `python3 -B scripts/pilot_summary.py records.json`. The input holds `schema` set to 1, one entry per check in `checks`, and optional weekly effort in `weeks`. Fields outside the closed record format are refused.

The summary groups observed records by team and week and replaces team names with numbers. A repeated check counts once, and its latest adjudication wins, so a later customer rejection replaces an earlier confirmed catch. Simulated records are left out of every count.

Precision is developer-confirmed catches over adjudicated warnings. False alerts are measured against adjudicated clean checks. Cost per accepted change includes failed attempts. Missing pricing, unverified acceptance or no accepted change leaves that figure unknown. This summary does not validate a pilot on its own. Validation needs the separately reviewed pilot evidence: two teams over two weeks, at least 30 supported checks, and owner review of retention and actual costs.

## Recovery loop rehearsal

Run `python3 -B scripts/controller_smoke.py --recovery-fixture` to drive the real factory clients against a scripted in-memory device. The rehearsal covers issue intake, a checked repair, a refused premature delivery, an observed merge, verification of the merged bytes, a canary, and recovery from an unhealthy canary. Each write loses its first reply, and the next step reads back the saved operation by name.

The output records the scripted interventions, elapsed time, blocked work and generation transitions. A missing post-merge check stops before deployment planning for the merged change. Keep these results labelled as simulated. They do not show unattended production safety or any comparison with human change rates.

### Opt-in controller settings

- `mergedSource` (`repoId`, `maxAgeSeconds`) restricts delivery of a single-pipeline program to an operator-written record in `factory/merges/<program>.json`. The record names the merged revision, its archive digest, a signed passing receipt for those bytes in `factory/verification/receipts/`, and a target approval.
- `canary.recoverySeconds` binds canary samples to one generation, expires stale samples and tests the rollback target before promotion. Set it above `soakSeconds`. An unknown rollout outcome stops automatic retries. If a canary is held, check `releases.<program>.incidents` before starting a replacement.
- `escalate` writes one incident event to `factory/outbox` after a failed recovery. Owners see the event and its delivery state in `factory.progress` history under `releases.<program>.incidents[].escalation`. No recipient is configured by default. An optional loopback sink in `factory/incidents.json` must acknowledge the event `id` in `acknowledged`. An uncertain send stays `uncertain`.

A merge record contains `state` (`merged`), `repo_id`, `change`, `method` (`merge`, `squash` or `rebase`), `proposed`, `revision`, `archive_sha256`, `observed_ms`, `receipt` and `approval`. The approval contains `program`, `environment`, `isolation` and `archive_sha256`. The pipeline source must already pin that revision and archive.

### Separate live lab drill

Run the live drill apart from the fixture, in a disposable lab with a real sandbox backend and an operator present. Start from the live [controller smoke](FACTORY_AUTONOMY.md) setup, then enable the opt-in settings above for a staging program. Record the actual interventions, elapsed time, cost and generation changes. Do not merge results with fixture output or point the drill at production.
