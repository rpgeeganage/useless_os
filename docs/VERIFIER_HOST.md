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

## Verifier server image

`image/Dockerfile.verifier` is a separate server target. It builds the device binary and `verify_check` with the locked dependencies, adds only reviewed runtime packages, and ships no model. The existing Core, desktop and Pi builds stay as they are. Desktop code from the shared binary is still present in that binary.

The image never creates its own home. An operator provisions `/var/lib/useless` with `init`, enrolls callers and boots it before starting the container. An unprovisioned home stops at startup, and the verifier profile refuses to listen without enrolled authentication.

```sh
python3 -B scripts/check_verifier_image.py inventory.json
```

The offline checker reviews a supplied inventory of added packages, files, environment, user, entrypoint, mounts and provisioning. It rejects missing binaries, browser or audio packages, default privilege, secret material, a bundled model and unreviewed startup settings. A passing inventory does not qualify an image.

Rehearse the live build on an isolated disposable host. Build the image there with `docker build -f image/Dockerfile.verifier .`, then confirm that an empty volume stops, an unenrolled home refuses to listen, and a provisioned home accepts only enrolled callers. Record the image digest and never publish the rehearsal image.

## Restore rehearsal

```sh
python3 -B scripts/verification_smoke.py --restore
```

This disposable rehearsal uses test-only secrets and no container engine. It stops a verifier home, takes a private backup and restores it into a new home. The signer key is held separately and must match the pinned public key. The approvals recorded at backup time must match the operator's independent record. A partial or altered backup, a wrong signer, a missing approval or an occupied destination is refused. The restored home keeps the attempt ledger, receipts and caller revocations. Pending checks are listed for inspection and are never submitted again.

A real restore drill is a separate field exercise on disposable data. Keep the original home until the new one has been checked. To roll back, stop the new instance and return to the original home.

Restore approved offline dependencies from a kit exported on the provisioning host with the [maintenance tool](FACTORY_APPLICATIONS.md). Audit the result after import.

```sh
python3 -B -m examples.factory.maintenance import --home "$OTHER_HOME" --folder offline-kit
python3 -B -m examples.factory.maintenance import --home "$OTHER_HOME" --folder offline-kit --toolchain --sha256 "$TRUSTED_ARCHIVE_DIGEST"
python3 -B -m examples.factory.maintenance audit --home "$OTHER_HOME"
```

Wheel imports copy only blobs whose digests the target host already approves. The toolchain image also needs a digest that was pinned independently of the kit.
