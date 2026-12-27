# Verifier host runbook

This runbook checks a saved conformance record. It does not run the suite and it does not write a validation result. Fixtures used with the checker are simulated.

Use a disposable Linux host. Follow the lab protocol for account separation, a preloaded image and a dedicated engine account. A container UID alone is not account separation.

## Record

Save the JSON printed by the full runtime conformance suite. Keep the operator host manifest beside it, outside the product validation directory.

The manifest must name `os`, `architecture`, `revision`, `image_id`, `backend`, `daemon`, `account_separation` and `simulated`. `simulated` is a boolean label. `revision` is 40 lowercase hex characters. `daemon` and `image_id` must be non-empty.

```sh
python3 -B scripts/check_verification_run.py RECORD MANIFEST
```

The checker reports missing fields and refuses an ARM host, a subset suite, a duplicate stage, a malformed stage row, missing cleanup, an empty daemon, an invalid revision or a changed image. The current conformance JSON does not record an observed image ID. When that field is absent, the checker reports `image_id_unobserved` and still refuses field qualification. A schema pass is not a lab qualification and grants no permission to start a pilot.
