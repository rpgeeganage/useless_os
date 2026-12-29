---
name: verify-change
description: Verify a factory patch, Ed25519 manifest, file edits and CycloneDX SBOM against an independently pinned key before handing off a change.
---

# Verify a change outside the device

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
