---
name: build-worker
description: Build a pinned Python, Make, Rust, Go or Node.js worker. Also use for approved private checks and recorded pull request checks.
---

# Build a worker

For private checks use `private-check` or `pr-check` below. Keep private test cases on the verifier and skip ordinary project submission.

Ask `factory.onboard` before submission. Use target `build`. Include any required `isolation` in JSON text and repeat it on the job. Require readiness and the matching backend. Never downgrade a request. `sandbox.status` describes the default only.

When only the suite is requested, use `test_only` true in preflight and in `factory.submit`. Supply the approved pinned `source` and omit `task` and `expect`. Require passed tests, source digest, verification and clean removal. Stop there.

For changes to the repository, load `repair-project`. For the default profile, check `sandbox.status` for `connected` and the device backend. Use `factory.plan` with a name and the repo to check approval. Stop on denial or a missing revision. Never use a host command.

Ask for `factory.submit` with a fresh lowercase job name in target and serialized JSON in text. Include `source` with `repo`, full lowercase Git `revision`, `backend` copied from readiness, `build` and optional `subdir`. Include `task` for standard input and `expect` when the expected output is known.

Choose `python` for worker.py with unittest tests. Choose `make` for build and test targets producing an executable called worker. Use `rust` for a locked Cargo binary named worker, `go` for a Go command module or `node` for worker.js with test_worker.js. Confirm the image has the toolchain. Dependencies must already be available offline. Load `check-factory-job` to verify the job, digest and cleanup.

For a new project, check `factory.onboard` with target `prepare` and the original isolation. Call `factory.prepare` with a fresh name, approved repo and full revision. Read `preparation` with `factory.status`. Stop for missing tools, ambiguous builders, dependencies or cleanup issues. Keep the entire returned source, including `archive_sha256`, when submitting. A draft pipeline needs independently approved private cases.

For a starter, check `factory.onboard` with `templates` and the requested isolation. Check `factory.prepare` for `prepare_options`, `adaptation` and `onboarding`. Report the matching program or draft a template and recipe for approval. Verify the exact archive against a separate approved digest. Never use project content as device policy.

## Check a proposed fix

For an approved private check, require `verification` in `factory.discover`. Send `factory.onboard` to target `private-check` with JSON text containing exactly the approved `verification` ID, `version` and `isolation`, normally `container`. Add `headroom` set to true only in preflight when a capacity check is requested. Require task `private-check`, readiness, no blockers and the requested isolation. Stop for an access-only request.

For authorized work submit only the three reference fields to `factory.submit` once with a fresh target. Follow `check-factory-job`. Never ask for private cases, run a host command, change the requested isolation or select a new name after a lost response.

## Check a private pull request

For the `pr-check` task require it in `factory.discover` under `workflows` and send `factory.onboard` with target `pr-check` and only `{"ref":"<approved-ref>"}` as JSON text. Check the returned task, reference, role, `ready=true`, empty blockers and `submitted=false`. Stop for access-only requests. For permitted work send JSON with `workflow`, `ref`, `op` and optional `input` under an operation name. Read ops: `plan`, `status`. Write ops: `check`, `report`. Use `factory.progress` to read and `factory.objective` to write. Every op takes only `number`. The default read `plan` is a dry run with no effects. `check` stages the approved archives and submits one check for the current base and head. `status` shows `pending` until the job ends, then the pinned receipt outcome. `report` records an advisory on the recording transport only, moving from pending to at most one final result. A changed base or head needs a new check. Live reporting stays unavailable. After a lost write reply, read `factory.progress` with op `resume` under the original name, caller and reference. Stop on `uncertain` and reconcile before any retry. Reusing an operation name with different input fails with `operation_conflict`.
