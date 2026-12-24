# Release readiness

[Useless OS](../README.md) · [Docs](INDEX.md) · [Tests](TEST.md) · [Open work](DEVELOPMENT_PLAN.md) · [Pilot](PILOT.md)

> [!IMPORTANT]
> **HOLD** · Offline checks and an isolated host demo are available. Bench callers can be enrolled with the local `enroll` command. There is no recorded live bench report, supported hardware target or completed pilot for this candidate.

## Candidate

| Field | Reviewed value |
| --- | --- |
| Review date | 2026-12-24 |
| Source | [`v0.1.0` branch](https://github.com/rpgeeganage/useless_os/tree/v0.1.0) after the Core and provider work. The previous review commit was [`75d17d1`](https://github.com/rpgeeganage/useless_os/commit/75d17d11e0cf10da5454959bb664d65c07befbdb). |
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
| [Python suites](TEST.md#1-host-checks) | **PASS** for 36 bench tests and 6 release manifest tests |
| [Client and evaluator](../examples/bench/README.md#try-it-offline) | **PASS** for the dry-run request plan and 100 case definitions |
| [Soak](TEST.md#soak-monitor) | **PASS** for a dry-run schedule of 10,080 slots |
| Clippy and full locked test suite | **PASS** on this Mac for `cargo fmt`, Clippy `-D warnings`, lib 85, runtime 112 and web 29. Hosted Linux and macOS remain **UNRUN** for this revision. |
| Hosted [Linux and macOS checks](../.github/workflows/check.yml) | **UNRUN** for this review. The maintainer should attach matching run links and commit IDs. |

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
| Authenticated first boot of a signed bench image | **UNRUN** · Local `enroll` can turn on authentication without opening the listener. A named-image trial is still unrecorded. |
| Host bench enrollment and isolation | **PASS** · A disposable bench home enrolled two callers. Caller A staged and read `run-27.log`. Caller B was denied. Bench `llm.configure` stayed refused. |
| Development fake-provider investigation | **PASS** · A configured loopback provider wrote `report-27.txt`. The job checker verified the remaining disk fault. Caller B could not read the report. This is not a live Qwen or Groq result. |
| Qwen investigation and isolation | **UNRUN** · The device operator should retrieve a fresh report, check its reasoning, verify a second caller cannot read it and record cold start separately. |
| Groq manual check | **UNRUN** · The operator should set a Groq endpoint and model, store the key in the hidden prompt, probe, and confirm the key is absent from status, history and receipts. |
| Full live evaluation | **BLOCKED** · The evaluator maintainer needs a live runner. The [reference client](../examples/bench/README.md#live-reference-client) covers one workflow. The evaluator stops at preflight. |

### Device

| Evidence needed | Status and owner |
| --- | --- |
| Rebuilt [Docker image](DOCKER.md) and [bootable images](IMAGE.md) | **PASS** for a local ARM64 Core image: `driver: none`, no `llama-cli`, `disk.read` worked, language returned `inference_unavailable`. Local and bench images, plus ISO and Pi artifacts, remain **UNRUN** for this revision. |
| ARM64 and x86-64 EFI, persistent VM and Pi | **UNRUN** · The builder should boot each claimed target, check login and test persistent storage where applicable. |
| Private bind, TLS forwarding and restart | **UNRUN** · The operator should demonstrate unauthenticated refusal and credential continuity on the actual deployment. |
| Seven days on one device | **BLOCKED** · The soak command produces a plan. The operator needs real samples, gaps, maintenance and restart records. |

The [packaging workflows](IMAGE.md#verify-what-was-packaged) have different manifest requirements. A passing manifest unit test cannot establish that a workflow produced the files required by the publishing step.

### Independent review

**UNRUN** · An independent reviewer should see a normal investigation, a policy refusal and an interrupted task on the intended build. Include the actor, effect, output, recovery decision and any operator intervention.

### Customer evidence

**UNRUN** · The founder should use the [five-developer worksheet](PILOT.md) to record baseline time, time to a checked result, support time, repeat use and whether anyone chooses paid continuation. Leave missing observations blank.

## Human checks

Record routine intervention as a failure of independent operation even if the final report was correct. Keep contradictory findings. Report which facts came from a person, a model, the retrieved file and the runtime's own records.

## Next missing evidence

1. Attach hosted results for the exact candidate, including any failures.
2. Demonstrate first enrollment on a fresh restricted device, then retrieve a real report with two distinct callers.
3. Fill the device and review rows with attributable evidence. Update the decision only after reviewing the outstanding risks.

When the candidate changes, start a new record with its commit, local changes, device, profile and model. Retain the earlier evidence under its original revision.
