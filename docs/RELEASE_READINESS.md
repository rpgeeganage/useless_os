# Release readiness

[Useless OS](../README.md) · [Docs](INDEX.md) · [Tests](TEST.md) · [Open work](DEVELOPMENT_PLAN.md) · [Pilot](PILOT.md)

> [!IMPORTANT]
> **HOLD** · Offline checks, Core/Remote configuration, and a named bench image trial are available. The live run-27 report named the remaining disk fault and left the recovered camera as `None`. There is no supported hardware target or completed pilot for this candidate.

## Candidate

| Field | Reviewed value |
| --- | --- |
| Review date | 2026-12-24 |
| Source | [`v0.1.0` branch](https://github.com/rpgeeganage/useless_os/tree/v0.1.0) working tree after [`7e5c257`](https://github.com/rpgeeganage/useless_os/commit/7e5c2576b528918ef3c0bda8e04a8547c6c5d85b). Named images below still identify `7e5c257` until rebuilt. The previous review commit was [`75d17d1`](https://github.com/rpgeeganage/useless_os/commit/75d17d11e0cf10da5454959bb664d65c07befbdb). |
| Package | [`Cargo.toml`](../Cargo.toml) declares `0.0.3`. The [`v0.0.3` release tag](https://github.com/rpgeeganage/useless_os/tree/v0.0.3) points to an earlier commit. |
| Local environment | macOS, development inputs, stub driver, disposable home for CLI checks |
| Supported profile and hardware | None claimed |

## Evidence classes

**PASS** applies only to the stated check. **UNRUN** means no matching run is recorded here. **BLOCKED** identifies a missing prerequisite. A failing check should keep its failure details and the revision that produced them.

### Code

| Local check | Result |
| --- | --- |
| `cargo fmt --all -- --check` and `cargo build --locked --offline` | **PASS** |
| [Host walkthrough](LEARN.md) | **PASS** for initialization, two boots, memory search after restart, skill list and read, file round trip, recovery status and a preview without a report write |
| [Local enrollment](LEARN.md#2-initial-passphrases) | **PASS** for development passphrase setup, authentication status and caller issue, list and revocation via CLI |
| [Catalog comparison](TEST.md#documentation-checks) | **PASS** for 157 actions in each development policy, 12 bench actions, 93 skill links and three driver configuration rows |
| [Python suites](TEST.md#1-host-checks) | **PASS** for 37 bench tests and 6 release manifest tests |
| [Client and evaluator](../examples/bench/README.md#try-it-offline) | **PASS** for the dry-run request plan and 100 case definitions |
| [Soak](TEST.md#soak-monitor) | **PASS** for a dry-run schedule of 10,080 slots |
| Clippy and full locked test suite | **PASS** on this Mac for `cargo fmt`, Clippy `-D warnings`, lib 86, runtime 118 and web 29. |
| Hosted [Linux and macOS checks](../.github/workflows/check.yml) | **PASS** for [`7e5c257`](https://github.com/rpgeeganage/useless_os/actions/runs/51477192439): [macOS](https://github.com/rpgeeganage/useless_os/actions/runs/51477192439/job/159080661539) and [Ubuntu](https://github.com/rpgeeganage/useless_os/actions/runs/51477192439/job/159080661931). A later candidate needs its own hosted run. |

<details>
<summary>Why older test counts differ</summary>

The earlier development notes recorded these local locked-suite results on 2026-12-23. Both runs included uncommitted changes. They describe their own working trees.

| Earlier base | Unit | Runtime | Web |
| --- | ---: | ---: | ---: |
| `5a4aa15` | 82 | 99 | 29 |
| `a6982d3` | 83 | 101 | 29 |

See [the development history](DEVELOPMENT_PLAN.md#earlier-observations) for older device experiments.

</details>

### Live model

| Evidence needed | Status and owner |
| --- | --- |
| Authenticated first boot of a signed bench image | **PASS** for named image `7e5c257` (`sha256:1cfe46010f7f19513073759496721f6d3b74d1d773a340da4e9bec716c490f62`). Local `enroll` issued two callers. Unauthenticated `/hello` and `/api/status` returned 401. |
| Host bench enrollment and isolation | **PASS** · A disposable bench home enrolled two callers, rotated one name, and revoked the other with `enroll --revoke`. Caller A staged and read `run-27.log`. Caller B was denied. Bench `llm.configure` stayed refused. |
| Development fake-provider investigation | **PASS** · A configured loopback provider wrote `report-27.txt`. The job checker verified the remaining disk fault. Caller B could not read the report. This is not a live Qwen or Groq result. |
| Qwen investigation and isolation | **FAIL** for facts on named image `7e5c257`. Task `task-1c0742aca10d6e3b` retrieved `report-27.txt` in about 262 seconds. The report named `disk full while saving` and wrote `recovered issue: None` after the camera restoration. Caller B was denied. A missing-evidence report returned `unknown`. A later checker now fails that recovered-issue miss. The first live attempt **FAIL**ed when the Docker daemon died. |
| Groq manual check | **UNRUN** · The operator should set a Groq endpoint and model, store the key in the hidden prompt, probe, and confirm the key is absent from status, history and receipts. |
| Full live evaluation | **BLOCKED** · The evaluator maintainer needs a live runner. The [reference client](../examples/bench/README.md#live-reference-client) covers one workflow. The evaluator stops at preflight. |

### Device

| Evidence needed | Status and owner |
| --- | --- |
| Rebuilt [Docker image](DOCKER.md) and [bootable images](IMAGE.md) | **PASS** for named ARM64 Core `7e5c257` (`sha256:a1f1500854ae27e9e858e0283d6028dfb6fd4905248780f318f02d08f1b7d8ac`): `driver: none`, no `llama-cli`, `disk.read` worked, language returned `inference_unavailable`. Named bench `7e5c257` booted and kept caller files across restart. ISO and Pi artifacts remain **UNRUN**. Current working-tree images are **UNRUN** until rebuilt. |
| ARM64 and x86-64 EFI, persistent VM and Pi | **UNRUN** · The builder should boot each claimed target, check login and test persistent storage where applicable. |
| Private bind, TLS forwarding and restart | **PASS** for the named bench container on `127.0.0.1:64227`: unauthenticated refusal, restart, and caller A still reading `report-27.txt`. TLS forwarding remains **UNRUN**. Named-image `enroll --revoke` is **UNRUN** on `7e5c257`, which lacks that command. |
| Seven days on one device | **BLOCKED** · The soak command produces a plan. The operator needs real samples, gaps, maintenance and restart records. |

The [packaging workflows](IMAGE.md#verify-what-was-packaged) have different manifest requirements. A passing manifest unit test cannot establish that a workflow produced the files required by the publishing step.

### Independent review

**UNRUN** · An independent reviewer should see a normal investigation, a policy refusal and an interrupted task on the intended build. Include the actor, effect, output, recovery decision and any operator intervention.

### Customer evidence

**UNRUN** · The founder should use the [five-developer worksheet](PILOT.md) to record baseline time, time to a checked result, support time, repeat use and whether anyone chooses paid continuation. Leave missing observations blank.

## Human checks

Record routine intervention as a failure of independent operation even if the final report was correct. Keep contradictory findings. Report which facts came from a person, a model, the retrieved file and the runtime's own records.

## Next missing evidence

1. Attach hosted results for the next candidate, including any failures.
2. Retrieve a live report that names both the recovered camera and the remaining disk cause.
3. Rebuild named images from the candidate, then fill the remaining device and review rows. Update the decision only after reviewing the outstanding risks.

When the candidate changes, start a new record with its commit, local changes, device, profile and model. Retain the earlier evidence under its original revision.
