---
name: verify-change
description: Verify signed changes and private receipts. Use for independent draft review, review eligibility, file edits, dependency evidence and Ed25519 manifests.
---

# Verify a change outside the device

For a draft or an eligibility question, use [workflow readiness](../factory-preflight/SKILL.md#typed-workflows) and the matching section below. For a private receipt, use [receipt readback](#read-back-a-private-check-receipt). Only use the patch procedure below for a signed source change.

Use the submitting enrollment. Require `completed`, `verified: true`, `verification: passed` and `cleanup: clear`. Collect the exact job name from the original submission. Obtain the device’s public provenance key in hex through an independently trusted channel. An authorized local agent can read `provenance_public_key` with `useless do factory.discover` after the first signed change. Compare the scope, submission time and request fingerprint when known to detect stale receipts. Never derive trust from the response being checked.

From the reviewed checkout, run the offline verifier with the expected job and key. Keep evidence private. Build the example once from prepared Cargo dependencies.

```sh
cargo build --locked --offline --example verify_factory
python3 -B examples/factory/submit.py "${JOB:?Set JOB}" --evidence |
  target/debug/examples/verify_factory "${JOB:?Set JOB}" "${FACTORY_PUBLIC_KEY:?Set the trusted public key}"
```

Require a successful exit and compare returned pipeline, source, workflow and artifact digests with the intended work. If the key or verifier is unavailable, report independent verification as unavailable. Stop on any mismatch. Inspect the actual patch for unexpected paths, deletions, mode changes and weakened tests. Report partial dependency coverage. A valid signature covers the recorded bytes. Approval, runtime safety and publication are separate decisions.

## Private verification receipts

A private verification receipt and a signed source change have different formats. For the former use the [offline check verifier](../../docs/PR_VERIFICATION.md#operator-only-evidence-export) with an independently trusted public key and both intended revisions. Keep the envelope in operator storage. Report a failed or inconclusive verdict separately from a malformed packet. Never offer a check receipt to `factory.publish`.

## Draft and review a private check

Use the `check-draft` task with actions `factory.discover`, `factory.onboard`, `factory.progress`, `factory.objective` through `python3 -B -m examples.factory.native`. An author proposes cases with `seconds` and either `cases` or `fixture` true. The author or builder calls `request-review`. A separate reviewer sends `decide` with the returned `binding` and `decision` approve or reject. The builder sees only the draft reference, state, editing time and rejection count. `withdraw` removes the approved check. Post-failure exceptions stay with the operator monitor and never change a verdict.

Read ops: `status`. Write ops: `propose`, `request-review`, `decide`, `withdraw`. After a lost write reply, use `resume` under the original name, caller and reference. Stop on `uncertain` and reconcile before any retry. Reusing an operation name with different input fails with `operation_conflict`. See the [how-to](../../docs/FACTORY_HOWTOS.md#draft-and-review-a-private-check).

## Read back a private check receipt

To verify a finished private check, send `factory.status` for the job with `{"receipt":{"version":"v3","base":"<40 hex>","head":"<40 hex>"}}`. The device checks the stored receipt against a public key the operator pinned for this caller. The response has exactly `job`, `version`, `base`, `head`, `outcome` and `cleanup`. `outcome` is `pass`, `fail` for a signed failure, `inconclusive`, `invalid` or `unavailable`. Only `pass` with `cleanup` `clear` succeeds. A missing pin or a changed definition gives `unavailable`. A stale revision, wrong issuer, renamed job or altered receipt gives `invalid`. Missing cleanup never passes. The receipt cannot be published, installed or read as a signed code change. Paired clients pipe `{"version":"v3","base":"<40 hex>","head":"<40 hex>"}` to `python3 -B examples/factory/submit.py JOB --receipt`.

## Explain review eligibility

Use the `review-eligibility` task with actions `factory.discover`, `factory.onboard`, `factory.progress` through `python3 -B -m examples.factory.native`. `status` takes `objective` and `revision`. The device evaluates stored CI, reviewer, path and receipt evidence. The strongest decision is `ready_for_review`, which only means a human reviewer can look. `merge_authority` and `deploy_authority` are always false. This decision is separate from the advisory check.

Read ops: `status`. Write ops: none. This task is read-only. Repeat the same request after a disconnect. See the [how-to](../../docs/FACTORY_HOWTOS.md#explain-review-eligibility).
