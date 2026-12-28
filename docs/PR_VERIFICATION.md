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
