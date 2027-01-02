# Local PR verification

Use this path only on a disposable device home. Fixture mode uses a fake runtime and is not a live engine run. Real-engine mode requires a working container daemon and must stop if that engine is missing.

## Setup

1. Build the device binary and the offline receipt checker.
2. Keep private archives and the check definition under the operator home.
3. Run the harness in fixture mode.

```sh
python3 -B scripts/verification_smoke.py --fixture
```

## Automated coverage

The Python and Rust fixture checks use a local Docker shim against a disposable Unix socket. The shim finishes writing each upload before the engine interprets it. A timeout or malformed transfer cannot stand in for a successful upload. Keep both harness tests enabled in CI. The missing-engine case runs separately.

## Paired or resident agent

Use the latest release or a reviewed build from `main`. Keep the same authorized caller throughout. A [paired profile](../skills/connection/SKILL.md) or a resident session must expose `factory.discover`, `factory.onboard`, `sandbox.status`, `factory.submit` and `factory.status`. Require the verification capability in discovery. Obtain an approved reference privately. This example uses a fictional ID and version.

```json
{"verification":"change-17","version":"v3","isolation":"container"}
```

For a paired client, save the approved reference as `reference.json` and run the read-only step. For a separately requested capacity check add `--headroom` after the operator prepares the [profile](VERIFIER_HOST.md#edge-preflight-and-recovery-exercise).

```sh
python3 -B examples/factory/submit.py --verification-preflight < reference.json
```

Require a ready verification task, no blockers and the requested isolation. **Stop after preflight for a read-only request.** With authorization, submit once under an unused name. Reconnect only to that job.

```sh
python3 -B examples/factory/submit.py refund-check-17 --wait 0 < reference.json
python3 -B examples/factory/submit.py refund-check-17 --verification-resume < reference.json
```

A resident caller sends the reference as JSON text to `factory.onboard` with target `private-check`. The device rejects missing, mixed or extra fields before reading any definition. Older clients may still use target `build`. Only this preflight may include `headroom` set to true. For authorized execution send the original three fields as text to `factory.submit` and the fresh job name as target. Read `factory.status` under that name. After a lost reply supply the original JSON in the status request and require `request_matches=true`. An unknown outcome requires inspection. Never retry by inventing a new name.

A pass requires the same name, `verification=true`, `status=completed`, `verified=true` and `cleanup=clear`. A pending response means work is unfinished. A failed job may be a mismatch or an infrastructure failure. With opt-in feedback, request status with text `feedback` and report the coarse category only. Leave private cases, diagnostics and signed packets with the operator.

## Routes, budget and feedback

A check may use `gvisor` or `microvm` only when `factory.discover` lists that route under `verification.isolations` and `private-check` readiness confirms the same backend. Otherwise stop. Each new job name spends one attempt from the shared budget. After a failed check, `factory.status` with text `feedback` returns one coarse category when the operator consented. `exhausted_attempts` has no next step. An `unstable` stability leaves the outcome uncertain. Paired clients use `python3 -B examples/factory/submit.py JOB --feedback`. A missing or withdrawn consent is reported as `feedback_unavailable`. The device keeps the original caller, request and deadline for the job.

## Agent receipt readback

To verify a finished private check, send `factory.status` for the job with `{"receipt":{"version":"v3","base":"<40 hex>","head":"<40 hex>"}}`. The device checks the stored receipt against a public key the operator pinned for this caller. The response has exactly `job`, `version`, `base`, `head`, `outcome` and `cleanup`. `outcome` is `pass`, `fail` for a signed failure, `inconclusive`, `invalid` or `unavailable`. Only `pass` with `cleanup` `clear` succeeds. A missing pin or a changed definition gives `unavailable`. A stale revision, wrong issuer, renamed job or altered receipt gives `invalid`. Missing cleanup never passes. The receipt cannot be published, installed or read as a signed code change. Paired clients pipe `{"version":"v3","base":"<40 hex>","head":"<40 hex>"}` to `python3 -B examples/factory/submit.py JOB --receipt`. The operator provisions the pin in owner-only `factory/verification/pins/<caller-id>.json` as `{"public_key":"<64 hex>"}`. The resident agent uses caller ID `operator`. The envelope stays in operator storage.

## Operator preparation

Use the [verifier runbook](VERIFIER_HOST.md). Keep the versioned definition and permitted callers under operator control. Pin the immutable source pair and both archive digests. Use a dedicated runtime whose reviewed wheel map exactly matches each revision’s pinned `requirements.txt`. Compute `dependency_sha256` over sorted UTF-8 lines of `name==version=wheel_sha256` with a final LF on each line. For an empty map hash zero bytes. Changed dependencies require a new preparation. No network install or host fallback is allowed.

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
cargo build --locked --example verify_check
target/debug/examples/verify_check "$JOB" "$VERSION" "$BASE" "$HEAD" "$TRUSTED_PUBLIC_KEY_HEX" < receipt.json
```

Use the job, version and full base and head revisions from independent records. Exit 0 means pass, 2 means invalid input or identity, 3 means a signed failure and 4 means inconclusive. Keep the original signed verdict after any separate review.

## Advisory pull request checks

The default command is an offline dry run. It sends no request and needs no credential. For a synthetic plan, put `{"host":"api.github.invalid","repo_id":101,"number":7}` in `operator.json`.

```sh
python3 -B examples/factory/pr_check.py --config operator.json
```

The CLI refuses `--report`. Only a recording transport is available. It simulates an advisory result for a same-repository PR. This is not a required merge check. Disable reporting in any downstream wrapper and keep live credentials outside this rehearsal. A new base or head needs fresh verification. An uncertain write requires reconciliation by exact identity.

## First private result

Start from the local refund rehearsal, then point the same operator home at one simulated private pull request. Initial trust is the operator credential and the pinned verifier key. Keep archives, receipts and the credential in private directories owned by the isolated account. The dry-run command needs no credential and sends no external request.

A failed revision and a later passing revision keep distinct receipts. A delayed result stays pending until the original job is read again. Restart reuses the saved journal. A changed base invalidates the old decision and needs a fresh run. Retry only the original job name. Private diagnosis stays in the operator home.

This path accepts one private same-repository branch. Record authoring time separately. Unsupported dependencies stay blocked. Recovery is to disable reporting and inspect the saved receipt. The escalation owner is the repository operator.

## Pilot usage and cost

Summarize de-identified local pilot records with `python3 -B scripts/pilot_summary.py records.json`. The input holds `schema` set to 1, one entry per check in `checks`, and optional weekly effort in `weeks`. Fields outside the closed record format are refused.

The summary groups observed records by team and week and replaces team names with numbers. A repeated check counts once, and its latest adjudication wins, so a later customer rejection replaces an earlier confirmed catch. Simulated records are left out of every count.

Precision is developer-confirmed catches over adjudicated warnings. False alerts are measured against adjudicated clean checks. Cost per accepted change includes failed attempts. Missing pricing, unverified acceptance or no accepted change leaves that figure unknown. This summary does not validate a pilot on its own. Validation needs the separately reviewed pilot evidence: two teams over two weeks, at least 30 supported checks, and owner review of retention and actual costs.

## Offline reviews

Use these commands only on approved local records in a reviewed checkout. They do not contact a model, provider or GitHub. Keep source records private. An agent with device-only access must request the result from the authorized holder of the records.

| Question | Command | Decision boundary |
| --- | --- | --- |
| Are two agents comparable? | `python3 -B scripts/agent_comparison.py agents.json` | Require the same task and suite. Keep unavailable agents and unknown prices separate. |
| What did accepted changes cost? | `python3 -B scripts/pilot_summary.py pilot.json` | Disclose missing prices and corrections. A synthetic sample gives no customer evidence. |
| Does a rendered plan match the manifest? | `python3 -B examples/factory/infra_review.py before.json after.json manifest.json` | Stop on unresolved values, removals or unsupported input. No infrastructure change is authorized. |

Use the synthetic input examples for [comparison](../tests/test_agent_comparison.py), [pilot metrics](../tests/test_pilot_summary.py) and [rendered plans](../tests/test_infra_review.py). For a blinded historical study follow [the trial worksheet](PR_TRIAL.md). Protect independent draft contents until a separate reviewer accepts them. [Acceptance drafting](../examples/factory/acceptance.py) and [dependency repair](../examples/factory/maintenance.py) are local helpers. They cannot self-approve or deploy a candidate.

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

## Draft and review a private check

Agents use the [`check-draft` task](FACTORY_HOWTOS.md#draft-and-review-a-private-check). An author proposes cases with `seconds` and either `cases` or `fixture` true. The author or builder calls `request-review`. A separate reviewer sends `decide` with the returned `binding` and `decision` approve or reject. The builder sees only the draft reference, state, editing time and rejection count. `withdraw` removes the approved check. Post-failure exceptions stay with the operator monitor and never change a verdict.

Read ops: `status`. Write ops: `propose`, `request-review`, `decide`, `withdraw`. The operator stores `factory/native/check-draft/<ref>.json` with mode 0600. It holds `roles` for `author`, `reviewer` and `builder` and `data` with `template`, `ticket`, `review_seconds` and optional `fixture`.

## Check a private pull request

Agents use the [`pr-check` task](FACTORY_HOWTOS.md#check-a-private-pull-request). Every op takes only `number`. The default read `plan` is a dry run with no effects. `check` stages the approved archives and submits one check for the current base and head. `status` shows `pending` until the job ends, then the pinned receipt outcome. `report` records an advisory on the recording transport only, moving from pending to at most one final result. A changed base or head needs a new check. Live reporting stays unavailable.

Read ops: `plan`, `status`. Write ops: `check`, `report`. The operator record holds `approved`, `template`, approved `archives` digests and `max_age` under role `checker`. Recorded remote metadata lives in `factory/native-remote/pr-check/<ref>.json` with archives beside it in `<ref>/`.

## Explain review eligibility

Agents use the [`review-eligibility` task](FACTORY_HOWTOS.md#explain-review-eligibility). `status` takes `objective` and `revision`. The device evaluates stored CI, reviewer, path and receipt evidence. The strongest decision is `ready_for_review`, which only means a human reviewer can look. `merge_authority` and `deploy_authority` are always false. This decision is separate from the advisory check.

Read ops: `status`. Write ops: none. The operator record holds `objective`, `program`, `approved`, `binding` and `policy` under role `reader`. Observed `installation`, `pull` and `evidence` live in `factory/native-remote/review-eligibility/<ref>.json`.

## Review a rendered infrastructure plan

Agents use the [`infra-review` task](FACTORY_HOWTOS.md#review-a-rendered-infrastructure-plan). `review` compares the pinned baseline and candidate rendered plans with the pinned manifest as data. It returns `decision`, `write_authority` false, `changes`, `unresolved`, bounded `reasons` under opaque resource aliases and the next reviewer action. Identical plans give `unchanged`. A capacity increase inside the manifest limits gives `within_manifest`. An unapproved removal gives `blocked` with `unexpected_removal`. Duplicate resources, unsupported formats and ambiguous ownership give `refused`. A favorable review cannot authorize any change.

Read ops: `review`. Write ops: none. The operator stores `baseline.json`, `candidate.json` and `manifest.json` as private files of at most 1 MiB in `factory/native/infra-review/<ref>/`. The record holds `baseline_sha256`, `candidate_sha256`, `manifest_sha256` and `owners` mapping each resource to one owner under role `reviewer`.
