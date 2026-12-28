# Local PR verification

Use this path only on a disposable device home. Fixture mode uses a fake runtime and is not a live engine run. Real-engine mode requires a working container daemon and must stop if that engine is missing.

## Setup

1. Build the device binary and the offline receipt checker.
2. Keep private archives and the check definition under the operator home.
3. Run the harness in fixture mode for automated checks.

```sh
python3 -B scripts/verification_smoke.py --fixture
```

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
