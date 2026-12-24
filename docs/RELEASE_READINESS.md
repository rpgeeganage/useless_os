# Release readiness

[Useless OS](../README.md) · [Docs](INDEX.md) · [Tests](TEST.md) · [Open work](DEVELOPMENT_PLAN.md) · [Pilot](PILOT.md)

> [!IMPORTANT]
> **HOLD** · A Development Groq investigation on `ff80859` named the recovered camera and the remaining disk cause. Named bench `015c90d` still has the earlier recovered-issue `None` miss. There is no supported hardware target or completed pilot for this candidate.

## Candidate

| Field | Reviewed value |
| --- | --- |
| Review date | 2026-12-24 |
| Source | [`v0.1.0` branch](https://github.com/rpgeeganage/useless_os/tree/v0.1.0) at [`a6dd0db`](https://github.com/rpgeeganage/useless_os/commit/a6dd0dbb24febaf8ad2aa318283344d2e57527ba). Named Docker images and the Core ISO below identify [`015c90d`](https://github.com/rpgeeganage/useless_os/commit/015c90df12c0dfab8a30280cce5d2de8a364565b). The previous review commit was [`785bf60`](https://github.com/rpgeeganage/useless_os/commit/785bf609ada57bba8bfaee8de4cddbad7905a445). |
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
| Clippy and full locked test suite | **PASS** on this Mac for `cargo fmt`, Clippy `-D warnings`, lib 89, runtime 121, web 29 and Python 43 on `ff80859`. An earlier full web run on `83c48cc` failed `t08_owner_receives_identity_origin_and_ids` with an empty HTTP body. Isolated and serial reruns of that earlier tree passed 29. Ubuntu `75866d2` failed `llm_update_swaps_a_resigned_model` because a same-length model rewrite reused a one-second hash cache. |
| Hosted [Linux and macOS checks](../.github/workflows/check.yml) | **PASS** for [`a6dd0db`](https://github.com/rpgeeganage/useless_os/actions/runs/51540085893), [`fb1b140`](https://github.com/rpgeeganage/useless_os/actions/runs/51533728424), [`785bf60`](https://github.com/rpgeeganage/useless_os/actions/runs/51533135612), [`c788dd3`](https://github.com/rpgeeganage/useless_os/actions/runs/51532391898), [`b095979`](https://github.com/rpgeeganage/useless_os/actions/runs/51522089673), [`7fdef8d`](https://github.com/rpgeeganage/useless_os/actions/runs/51518446757), [`015c90d`](https://github.com/rpgeeganage/useless_os/actions/runs/51515445614), [`a4faee7`](https://github.com/rpgeeganage/useless_os/actions/runs/51513268841), [`0438071`](https://github.com/rpgeeganage/useless_os/actions/runs/51510483282), [`ab0d9cc`](https://github.com/rpgeeganage/useless_os/actions/runs/51509582921), [`83c48cc`](https://github.com/rpgeeganage/useless_os/actions/runs/51504446157) and [`7e5c257`](https://github.com/rpgeeganage/useless_os/actions/runs/51477192439). [`75866d2`](https://github.com/rpgeeganage/useless_os/actions/runs/51502154294) passed on macOS and failed on Ubuntu. |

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
| Authenticated first boot of a signed bench image | **PASS** for named image `015c90d` (`sha256:c14c9c4208d34c41552e9f2adddb433edb498256c834cefcc4b73496df87ad16`). Local `enroll` issued two callers. Unauthenticated `/hello` and `/api/status` returned 401. Discovery advertised the 12 bench actions and omitted `llm.configure`. The earlier `75866d2` boot remains recorded under that revision. |
| Host bench enrollment and isolation | **PASS** · A disposable bench home enrolled two callers, rotated one name, and revoked the other with `enroll --revoke`. Caller A staged and read `run-27.log`. Caller B was denied. Bench `llm.configure` stayed refused. |
| Development fake-provider investigation | **PASS** · A configured loopback provider wrote `report-27.txt`. The job checker verified the remaining disk fault. Caller B could not read the report. Desktop and phone Device forms saved a dummy key, probed Ready, and kept the key off the page. This is not a live Qwen or Groq result. |
| Qwen investigation and isolation | **FAIL** for facts on named image `015c90d`. Task `task-59b6c647feb334d0` retrieved `report-27.txt` in 314.398 seconds. Delivery and fields passed. The report named `disk full while saving` and wrote `recovered issue: None` after the camera restoration. The device job checker left `verified: false`. Caller B was denied. After restart, caller A still read the same report. A missing-evidence report on caller B, task `task-8da81415f32ec3b4`, said the cause was not recorded and omitted the `unknown` marker. The device job checker left `verified: false` for a field check. An earlier `a4faee7` live report named both the restored camera and the remaining disk cause, but that file used literal `\n` sequences and a paraphrased recovery sentence, so the checkers of that revision left it unverified. The same recovered-issue `None` miss occurred on `75866d2` task `task-4ff0aedb62b70643` and `7e5c257` task `task-1c0742aca10d6e3b`. The first `7e5c257` live attempt **FAIL**ed when the Docker daemon died. |
| Groq manual check | **PASS** on a disposable Development home from `c788dd3`. The Device form saved `https://api.groq.com/openai/v1` and `qwen/qwen3.8-27b`. The key was stored through the secret endpoint used by the password field, mode `0600`. Probe returned ready. One language turn asked for free disk space and applied `disk.read`. Status, history, receipts and the page omitted the key. The first ordinary-language reply named the signed stub model rather than the remote model. An earlier turn on `b095979` with `openai/gpt-oss-20b` failed because the provider rejected more than 128 tools. Named `015c90d` images do not include this host fix. |
| Groq investigation and isolation | **PASS** for facts on a disposable Development home from `ff80859` with `qwen/qwen3.8-27b`. Task `task-acefbccc6f325765` completed in 5.414 seconds. The retrieved `report-27.txt` named `disk full while saving` as the unresolved cause and named the camera disconnect as the recovered issue. Delivery, fields and facts passed. The device job checker left `verified: true`. Caller B was denied. A missing-evidence report on caller B, task `task-039c7f4470781bc8`, kept `unknown`. Earlier Groq attempts on `fb1b140` **FAIL**ed: task `task-4a429f58a79ff980` wrote a truncated unlabeled report, and task `task-bc25e2f9d9074f81` named both facts in headings without colons, so that revision's checkers left it unverified. Two later `ff80859` attempts retrieved verified reports, but those A2A tasks ended at the tool-round limit after extra appends. The uncertainty line in the completed report is only `-`. Named `015c90d` images do not include this host fix. |
| Full live evaluation | **BLOCKED** · The evaluator maintainer needs a live runner. The [reference client](../examples/bench/README.md#live-reference-client) covers one workflow. The evaluator stops at preflight. |

### Device

| Evidence needed | Status and owner |
| --- | --- |
| Rebuilt [Docker image](DOCKER.md) and [bootable images](IMAGE.md) | **PASS** for named ARM64 Core `015c90d` (`sha256:a38839b03c1135e29da3fa36d98f3fd64f2ea285a566fc115af3b80b43105342`): `driver: none`, no `llama-cli`, enrolled A2C `disk.read` worked, language returned `inference_unavailable`, and named `llm.configure` stayed omitted. Named bench `015c90d` booted. The Core ARM64 ISO `sha256:5f0a0f508ae49d9de4598cc0cd466a71ff989f79ad6c32aa45ce1f26df954e15` and a copy of the matching VM disk `sha256:f75713792e956b27796fe6af711fde3f6ef9d8424cc6e838efe64df0847c4818` both returned hello 200, the agent card 200 and unauthenticated `/api/status` 401 under QEMU. Hello advertised Core and `inference_unavailable`. The ISO payload binary matched the Core image. Pi artifacts remain **UNRUN**. Earlier Core `75866d2` and ISO `2f0ac82c…` boots remain recorded under those revisions. |
| ARM64 and x86-64 EFI, persistent VM and Pi | **PASS** for ARM64 Core ISO and VM-disk QEMU boot with public discovery and unauthenticated refusal. Serial login, enrolled ISO callers, a file kept across disk restart, x86-64 EFI and Pi remain **UNRUN**. |
| Private bind, TLS forwarding and restart | **PASS** for the named bench container on `127.0.0.1:64331`: unauthenticated refusal, restart, and caller A still reading `report-27.txt`. `enroll --revoke` on this `015c90d` container remains **UNRUN**. The earlier `75866d2` container on `127.0.0.1:64229` recorded revoke then 401. TLS forwarding remains **UNRUN**. |
| Seven days on one device | **BLOCKED** · The soak command produces a plan. The operator needs real samples, gaps, maintenance and restart records. |

The [packaging workflows](IMAGE.md#verify-what-was-packaged) have different manifest requirements. A passing manifest unit test cannot establish that a workflow produced the files required by the publishing step.

### Independent review

**UNRUN** · An independent reviewer should see a normal investigation, a policy refusal and an interrupted task on the intended build. Include the actor, effect, output, recovery decision and any operator intervention.

### Customer evidence

**UNRUN** · The founder should use the [five-developer worksheet](PILOT.md) to record baseline time, time to a checked result, support time, repeat use and whether anyone chooses paid continuation. Leave missing observations blank.

## Human checks

Record routine intervention as a failure of independent operation even if the final report was correct. Keep contradictory findings. Report which facts came from a person, a model, the retrieved file and the runtime's own records.

## Next missing evidence

1. Fill the remaining serial-login, Pi, x86-64 and independent-review rows. Update the decision only after reviewing the outstanding risks. Named bench `015c90d` still has the earlier live Qwen fact miss.

When the candidate changes, start a new record with its commit, local changes, device, profile and model. Retain the earlier evidence under its original revision.
