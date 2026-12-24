# Release readiness

[Useless OS](../README.md) · [Docs](INDEX.md) · [Tests](TEST.md) · [Open work](DEVELOPMENT_PLAN.md) · [Pilot](PILOT.md)

> [!IMPORTANT]
> **HOLD** · Offline checks, Core/Remote configuration, and a named bench image trial are available. The live run-27 report named the remaining disk fault and left the recovered camera as `None`. There is no supported hardware target or completed pilot for this candidate.

## Candidate

| Field | Reviewed value |
| --- | --- |
| Review date | 2026-12-24 |
| Source | [`v0.1.0` branch](https://github.com/rpgeeganage/useless_os/tree/v0.1.0) at [`3a57f1d`](https://github.com/rpgeeganage/useless_os/commit/3a57f1d07e7d4904768b1267de11bde38bc70159). Named Docker images below still identify `75866d2`. The Core ISO rebuild used that Core image plus the `3a57f1d` console unit. The previous review commit was [`75d17d1`](https://github.com/rpgeeganage/useless_os/commit/75d17d11e0cf10da5454959bb664d65c07befbdb). |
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
| Clippy and full locked test suite | **PASS** on this Mac for `cargo fmt`, Clippy `-D warnings`, lib 87 and runtime 119. The first full web run failed `t08_owner_receives_identity_origin_and_ids` with an empty HTTP body. An isolated rerun and a serial web rerun both passed 29. Ubuntu `75866d2` failed `llm_update_swaps_a_resigned_model` because a same-length model rewrite reused a one-second hash cache. |
| Hosted [Linux and macOS checks](../.github/workflows/check.yml) | **PASS** for [`7e5c257`](https://github.com/rpgeeganage/useless_os/actions/runs/51477192439) and [`83c48cc`](https://github.com/rpgeeganage/useless_os/actions/runs/51504446157). [`75866d2`](https://github.com/rpgeeganage/useless_os/actions/runs/51502154294) passed on macOS and failed on Ubuntu. Hosted checks for [`3a57f1d`](https://github.com/rpgeeganage/useless_os/commit/3a57f1d07e7d4904768b1267de11bde38bc70159) remain **UNRUN** until that run finishes. |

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
| Authenticated first boot of a signed bench image | **PASS** for named image `75866d2` (`sha256:cb6ed4c86cc1761cd54db6eb1ed84d566a0fbacb787b9528c7a2085d65b2055b`). Local `enroll` issued two callers. Unauthenticated `/hello` and `/api/status` returned 401. The earlier `7e5c257` boot remains recorded under that revision. |
| Host bench enrollment and isolation | **PASS** · A disposable bench home enrolled two callers, rotated one name, and revoked the other with `enroll --revoke`. Caller A staged and read `run-27.log`. Caller B was denied. Bench `llm.configure` stayed refused. |
| Development fake-provider investigation | **PASS** · A configured loopback provider wrote `report-27.txt`. The job checker verified the remaining disk fault. Caller B could not read the report. This is not a live Qwen or Groq result. |
| Qwen investigation and isolation | **FAIL** for facts on named image `75866d2`. Task `task-4ff0aedb62b70643` retrieved `report-27.txt` in 305.277 seconds. Delivery and fields passed. The report named `disk full while saving` and wrote `recovered issue: None` after the camera restoration. The device job checker left `verified: false`. Caller B was denied. A missing-evidence report on caller B returned `unknown` and verified. The same recovered-issue miss occurred on `7e5c257` task `task-1c0742aca10d6e3b`. The first `7e5c257` live attempt **FAIL**ed when the Docker daemon died. |
| Groq manual check | **UNRUN** · The operator should set a Groq endpoint and model, store the key in the hidden prompt, probe, and confirm the key is absent from status, history and receipts. |
| Full live evaluation | **BLOCKED** · The evaluator maintainer needs a live runner. The [reference client](../examples/bench/README.md#live-reference-client) covers one workflow. The evaluator stops at preflight. |

### Device

| Evidence needed | Status and owner |
| --- | --- |
| Rebuilt [Docker image](DOCKER.md) and [bootable images](IMAGE.md) | **PASS** for named ARM64 Core `75866d2` (`sha256:6af75722d5274571caca2706455b59c3f4f37b974afade86a4d0f90af2c97ad8`): `driver: none`, no `llama-cli`, enrolled A2C `disk.read` worked, language returned `inference_unavailable`. Named bench `75866d2` booted. A Core ARM64 ISO built from that image first reached systemd and then reset HTTP because the tty1 console ran as root and left `model.state` unreadable to the web service. After the console unit ran as `useless`, the rebuilt ISO `sha256:2f0ac82cc5cc6e9af2c62b1ff197a3ab100e7f084c8898d7bb1a7ad2b353caf1` and a copy of the matching VM disk both returned hello 200, the agent card 200 and unauthenticated `/api/status` 401 under QEMU. Pi artifacts remain **UNRUN**. |
| ARM64 and x86-64 EFI, persistent VM and Pi | **PASS** for ARM64 Core ISO and VM-disk QEMU boot with public discovery and unauthenticated refusal. Serial login, enrolled ISO callers, a file kept across disk restart, x86-64 EFI and Pi remain **UNRUN**. |
| Private bind, TLS forwarding and restart | **PASS** for the named bench container on `127.0.0.1:64229`: unauthenticated refusal, restart, caller A still reading `report-27.txt`, and `enroll --revoke caller-b` then 401 for B. TLS forwarding remains **UNRUN**. |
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
