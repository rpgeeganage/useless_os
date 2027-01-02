# Verifier host runbook

This runbook checks a saved conformance record. It does not run the suite and it does not write a validation result. Fixtures used with the checker are simulated.

Use a disposable Linux host. Follow the lab protocol for account separation, a preloaded image and a dedicated engine account. A container UID alone is not account separation.

## Record

Save the JSON printed by the full runtime conformance suite. Keep the operator host manifest beside it, outside the product validation directory.

The manifest must name `os`, `architecture`, `revision`, `image_id`, `backend`, `daemon`, `account_separation` and `simulated`. `simulated` is a boolean label. `revision` is 40 lowercase hex characters. `daemon` and `image_id` must be non-empty.

```sh
python3 -B scripts/check_verification_run.py RECORD MANIFEST
```

The checker reports missing fields and refuses an ARM host, a subset suite, a duplicate stage, a malformed stage row, missing cleanup, an empty daemon, an invalid revision or a changed image. For Docker, gVisor and Kata, the conformance runner on `main` resolves the local image through the selected daemon before every stage. It runs the stage by image ID and stops if the original reference changes. Check the report's `image_id` against an independently pinned manifest. OpenShell and older reports can lack an observed image ID. The checker reports `image_id_unobserved` for missing evidence, including a missing ID in a partially recorded set of stages. A schema pass is not a lab qualification and grants no permission to start a pilot.

## Verifier server image

`image/Dockerfile.verifier` is a separate server target. It builds the device binary and `verify_check` with the locked dependencies, adds only reviewed runtime packages, and ships no model. The existing Core, desktop and Pi builds stay as they are. The runtime includes the Python standard library. The build loads each workflow handler with the device's isolated interpreter flags. Test the dependencies alone with `docker build --target verifier-runtime -f image/Dockerfile.verifier .`. Desktop code from the shared binary is still present in that binary.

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

## Edge preflight and recovery exercise

To check whether this device has room for one approved verification, send the verification reference to `factory.onboard` with target `private-check` and `"headroom": true`. The operator first writes a private profile to `factory/verification-profiles/<id>.json` with `id`, `version`, `spec_sha256` of the exact verification file, `engine` set to `container`, `architectures` (`aarch64` or `x86_64`), `memory_mib`, `cpus` and `disk_mib`.

The reply shows each measurement against its requirement, or `unknown` when the device cannot measure it. A blocked reply names the memory, CPU, disk or runtime reason. The preflight allocates nothing and leaves resubmission to the agent that owns the work. A passing reply only permits the next submission request.

Run the optional simulated edge exercise:

```sh
python3 -B scripts/runtime_conformance.py --edge --simulate
```

The result is marked `simulated` and records target identity, capacity, a refusal of oversized work, a verified job interrupted by a simulated reboot, and readback after reconnecting. Unmeasured fields are `null`. The existing conformance suites are unchanged.

### Physical device drill

A physical drill needs its own authorization from the device operator. This tool only checks the recorded evidence.

1. Back up the device home privately before the drill and keep that backup off the device.
2. Pin the device identity and runtime digest independently of the record.
3. Run one disposable verified job, restart the device under operator supervision, and read the same job back without resubmitting it.
4. Save a JSON record with `schema` set to 1, `source` set to `recorded`, and the `identity`, `capacity`, `refusal`, `job`, `restart` and `readback` sections shown by the simulation.
5. Check the record with the pinned values.

```sh
python3 -B scripts/runtime_conformance.py --edge --record edge.json --device "$PINNED_DEVICE" --runtime-sha256 "$PINNED_RUNTIME_SHA256"
```

A nonzero exit lists the `blocked` reasons. Fix or recollect that evidence and rerun the same command. A consistent recorded result still needs independent review and does not qualify or claim support for any hardware.

To roll back, stop the drill instance and restore the pre-drill backup. To tear down, remove the disposable job and its sandbox, revoke the drill enrollment, delete temporary credentials, and confirm that no sandbox environments remain.

## Inspect stored host evidence

Agents use the [`host-evidence` task](FACTORY_HOWTOS.md#inspect-stored-host-evidence). `status` reads a stored run and image inventory. An inspector sees `evidence` as `simulated`, `format_validated`, `observed` or `blocked`, with `missing` evidence and the next owner step. A regular caller sees only `ready`. Nothing on the host is probed or changed.

Read ops: `status`. Write ops: none. The operator record holds `run`, `manifest`, `inventory`, `runtime` and an optional independent `observation`, with roles `inspector` and `caller`. `runtime` is the device runtime fingerprint.

## Rehearse a verifier restore

Agents use the [`restore-rehearsal` task](FACTORY_HOWTOS.md#rehearse-a-verifier-restore). `run` builds a disposable synthetic home, backs it up with the signing key held by a separate custodian and restores it into a new folder. It checks the signer against an independent pin, the ledger, permissions and revoked access. Pending work is listed and never reissued. The request accepts no home path and leaves the real home unchanged.

Read ops: `status`. Write ops: `run`. The operator record holds `scenario` as `restore`, `partial-backup`, `wrong-signer`, `missing-approval` or `occupied-home` under role `rehearser`.

## Report device continuity

Agents use the [`device-continuity` task](FACTORY_HOWTOS.md#report-device-continuity). `capacity` compares measured headroom with the exact approved verification profile and returns the approved `request`. `edge` summarizes the saved edge exercise and reports `architecture`, `restart`, `cleanup`, `signature_readback` and `evidence_source` separately. Unmeasured values are `unknown`. Neither op starts work, reboots, flashes, provisions, changes networking or moves a job.

Read ops: `capacity`, `edge`. Write ops: none. The operator record holds `request`, `profile_sha256` of the exact profile file, `device`, `runtime_sha256` and optional `verifier_key` under role `reader`. The caller must also be allowed by that verification. Save `edge` and an optional `receipt` with `base`, `head` and `packet` in `factory/native-remote/device-continuity/<ref>.json`.
