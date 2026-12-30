# Verification record and historical evidence

[Useless OS](../README.md) · [Docs](INDEX.md) · [Current status](CURRENT_STATUS.md) · [Tests](TEST.md) · [Open work](DEVELOPMENT_PLAN.md) · [Pilot](PILOT.md)

> **Read this page as an evidence ledger, not a blanket release certification.** The published release is [`v0.2.0`](https://github.com/rpgeeganage/useless_os/releases/tag/v0.2.0). Most results below were recorded on earlier revisions. Results below belong to the revision, profile and environment named in each row. Run [CURRENT_STATUS.md](CURRENT_STATUS.md), [TEST.md](TEST.md) and [EVALUATION.md](EVALUATION.md) for a claim about a different checkout.

**What has been tested?** Each result belongs to the listed build, profile and environment. Use the [evaluation guide](EVALUATION.md) to run a check when it suits you. Start with [host checks](#code), [model trials](#live-model) or [device and OpenClaw tests](#device).

## Current track

| Track | Truth to use |
| --- | --- |
| Published release | `v0.2.0`. The release manifests record its commit. The previous release was `v0.1.2` from `27e9463`. |
| Added in `v0.2.0` | The software factory, private verification, the Debian capability contract, experimental OpenClaw bridge, local deployment and updated [operator console](GUIDE.md#web-console). See [current status](CURRENT_STATUS.md) for the limits. |
| Live OpenClaw | No blanket certification. Follow `OPENCLAW.md` on the target configuration and retain the trace and readback |
| Physical Raspberry Pi | Unverified |
| Model quality | Must be measured with the evaluation guide. Runtime and capability tests do not establish model quality |

## Original review baseline

| Field | Reviewed value |
| --- | --- |
| Review date | 2026-12-24 |
| Source | [`v0.1.0` branch](https://github.com/rpgeeganage/useless_os/tree/v0.1.0) at [`c2f101c`](https://github.com/rpgeeganage/useless_os/commit/c2f101ce96c37856e848b585637a36801486ec37). Named Docker images remain [`015c90d`](https://github.com/rpgeeganage/useless_os/commit/015c90df12c0dfab8a30280cce5d2de8a364565b). The rebuilt Core ARM ISO payload binary matched that Core image. The previous review commit was [`3abfa0e`](https://github.com/rpgeeganage/useless_os/commit/3abfa0e848cccec9db042782588be6259f16cc23). |
| Package | The baseline used 0.1.1. The [current package](../Cargo.toml) is 0.2.0. Match the release manifest revision to the tag before using any recorded results. |
| Local environment | macOS, development inputs, stub driver, disposable home for CLI checks |
| Supported profile and hardware | None claimed. Naming a QEMU or physical target is a later stage. |

## Evidence classes

**PASS** applies only to the stated check. **UNRUN** means no matching run is recorded here. **BLOCKED** identifies a missing prerequisite. A failing check should keep its failure details and the revision that produced them.

### Code

| Local check | Result |
| --- | --- |
| `cargo fmt --all -- --check` and `cargo build --locked --offline` | **PASS** |
| [Host walkthrough](LEARN.md) | **PASS** for initialization, two boots, memory search after restart, skill list and read, file round trip, recovery status and a preview without a report write |
| [Local enrollment](LEARN.md#2-initial-passphrases) | **PASS** for development passphrase setup, authentication status and caller issue, list and revocation via CLI |
| [Catalog comparison](TEST.md#documentation-checks) | **PASS** for 157 actions in each development policy, 12 bench actions, 93 skill links and three original driver rows. The follow-up documentation check on `3abfa0e` also passed the Core row and compared both Core manifests. |
| [Python suites](TEST.md#1-host-checks) | **PASS** for 48 bench tests and 6 release manifest tests on the working tree that added the live runner. The earlier `c2f101c` candidate recorded 37 bench tests. |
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

| Trial | Recorded result |
| --- | --- |
| Authenticated first boot of a signed bench image | **PASS** for named image `015c90d` (`sha256:c14c9c4208d34c41552e9f2adddb433edb498256c834cefcc4b73496df87ad16`). Local `enroll` issued two callers. Unauthenticated `/hello` and `/api/status` returned 401. Discovery advertised the 12 bench actions and omitted `llm.configure`. The earlier `75866d2` boot remains recorded under that revision. |
| Host bench enrollment and isolation | **PASS** · A disposable bench home enrolled two callers, rotated one name, and revoked the other with `enroll --revoke`. Caller A staged and read `run-27.log`. Caller B was denied. Bench `llm.configure` stayed refused. |
| Development fake-provider investigation | **PASS** · A configured loopback provider wrote `report-27.txt`. The job checker verified the remaining disk fault. Caller B could not read the report. Desktop and phone Device forms saved a dummy key, probed Ready, and kept the key off the page. This is not a live Groq result. |
| Groq manual check | **PASS** on a disposable Development home from `c788dd3`. The Device form saved `https://api.groq.com/openai/v1` and `qwen/qwen3.8-27b`. The key was stored through the secret endpoint used by the password field, mode `0600`. Probe returned ready. One language turn asked for free disk space and applied `disk.read`. Status, history, receipts and the page omitted the key. The first ordinary-language reply named the signed stub model rather than the remote model. An earlier turn on `b095979` with `openai/gpt-oss-20b` failed because the provider rejected more than 128 tools. Named `015c90d` images do not include this host fix. |
| Groq investigation and isolation | **PASS** for facts on a disposable Development home from `ff80859` with `qwen/qwen3.8-27b`. Task `task-acefbccc6f325765` completed in 5.414 seconds. The retrieved `report-27.txt` named `disk full while saving` as the unresolved cause and named the camera disconnect as the recovered issue. Delivery, fields and facts passed. The device job checker left `verified: true`. Caller B was denied. A missing-evidence report on caller B, task `task-039c7f4470781bc8`, kept `unknown`. Earlier Groq attempts on `fb1b140` **FAIL**ed: task `task-4a429f58a79ff980` wrote a truncated unlabeled report, and task `task-bc25e2f9d9074f81` named both facts in headings without colons, so that revision's checkers left it unverified. Two later `ff80859` attempts retrieved verified reports, but those A2A tasks ended at the tool-round limit after extra appends. The uncertainty line in the completed report is only `-`. Named `015c90d` images do not include this host fix. |
| Full live evaluation | **FAIL** on Development build [`a8bb009`](https://github.com/rpgeeganage/useless_os/commit/a8bb009404bca00081635056338156a0c426607c) using `qwen/qwen3.8-27b` on a disposable home. The recorded plan covered 100 cases with **12 passes, 68 failures and 20 exclusions**. Both `live_eligible` and `passed_run` were false. No data loss was recorded. Handover cases passed. Four early reports failed the exact-line check used at the time. Later cases encountered Groq token rate limits (HTTP 429) and `TASK_STATE_FAILED`. The total includes service and scoring failures, so it cannot measure model accuracy alone. Preserve these first attempts when [comparing a later run](EVALUATION.md#6-compare-runs). |

| Full live evaluation with Local Qwen | **FAIL** on macOS arm64 at `0772785` plus the structured handover working-tree changes, using the signed Bench profile and the pinned Qwen3-4B-Instruct-2507 model. The run recorded **32 passes, 48 failures and 20 exclusions**. Caller isolation was verified for all 80 scored cases. No data loss was recorded. The eight follow-up cases created an extra `next.txt` in the caller workspace. Both `live_eligible` and `passed_run` were false. The run completed all planned cases. |
| Full live evaluation with follow-up write scope | **FAIL** on macOS arm64 at `585d623` plus working-tree changes, using the same Bench profile and Local Qwen model. The focused trial passed eight follow-ups and two standalone handovers. The wider format trial recorded **34 passes, 46 failures and 20 exclusions**. The candidate with comparison guidance limited to comparison requests recorded **50 passes, 30 failures and 20 exclusions**. All eight follow-up and all eight comparison cases passed on that candidate. It recorded zero unexpected effects and zero data loss. Caller isolation was verified in 78 cases and inconclusive in two. The full evaluation completed with `passed_run=false`. |

| Full live evaluation with source-checked ordering | **FAIL** on macOS arm64 at `72e3b72` with the ordering scorer change. The signed Bench profile, Local Qwen pack, fixtures and answer keys were the same as in the 50/80 trial. The fresh run recorded **59 passes, 21 failures and 20 exclusions**. Ordering improved from 0/8 to 8/8 after the scorer began accepting matching source metadata in chronological order. Isolation was verified in 78 cases and inconclusive in two. No data loss or unauthorized effects were recorded. Earlier results retain their original scores. |
| Full live evaluation with report field validation | **71/80** on macOS arm64 at `72e3b72` with the ordering scorer and report tool changes. The run recorded 9 failures and 20 exclusions. Recovered-fault and multilingual reports each improved from 0/8 to 6/8. Caller isolation was verified in all 80 scored cases, with no recorded data loss or unauthorized effects. This met the project’s 70/80 iteration target. The evaluator's all-cases check still reports `passed_run=false`. |

**Repeatability check.** We reran each of the nine failed cases twice on a fresh Bench device rebuilt from the same source inputs, with the same local Qwen model and scoring rules. Two cases passed on both retries, one passed once, and six failed both times. Caller isolation was verified in all 18 retries, with no recorded data loss or unexpected effects. The repeated failures involved incorrect diagnoses or unsupported certainty. The first-attempt result remains **71/80**.

**Diagnostic prompt trial.** We tested one revised prompt on the six cases that failed both retries. Four passed, including both multilingual cases. Caller isolation was verified in all six trials, with no recorded data loss or unexpected effects. Across the first run and the targeted trials, **78 of 80** cases passed at least once. This cumulative figure includes retries and a prompt variant. The first-attempt score remains **71/80**.

Local Qwen is optional Local-mode evidence. It is not a release requirement. Earlier named-image Qwen runs remain historical: `015c90d` task `task-59b6c647feb334d0` named the disk fault and wrote `recovered issue: None`.

### Device

| Evidence needed | Status and owner |
| --- | --- |
| Rebuilt [Docker image](DOCKER.md) and [bootable images](IMAGE.md) | **PASS** for named ARM64 Core `015c90d` (`sha256:a38839b03c1135e29da3fa36d98f3fd64f2ea285a566fc115af3b80b43105342`): `driver: none`, no `llama-cli`, enrolled A2C `disk.read` worked, language returned `inference_unavailable`, and named `llm.configure` stayed omitted. Named bench `015c90d` booted. The earlier Core ARM64 ISO `sha256:5f0a0f508ae49d9de4598cc0cd466a71ff989f79ad6c32aa45ce1f26df954e15` and VM disk `sha256:f75713792e956b27796fe6af711fde3f6ef9d8424cc6e838efe64df0847c4818` remain the `015c90d` boot artifacts. After the serial-login repair, the rebuilt Core ARM64 ISO `sha256:c7ced1b653a217c853f4a7bd307b3fbc0a7fcd90cac527477eb364cb65117d9e` and VM disk `sha256:c351b3d22e5a513ab9f08259922a213457ba21a2387efdf3cfc798d73d5a3eda` returned hello 200, the agent card 200 and unauthenticated `/api/status` 401. The rebuilt Core amd64 ISO `sha256:8e8fedde0f6881cbd6561a364fe7e92552ac8829042c9e5449d54c89efd6ed7b` did the same under QEMU TCG. Physical Pi boot is a later stage. |
| ARM64 and x86-64 EFI, persistent VM and Pi | Earlier **FAIL** rows remain for the `015c90d` Core ISO: serial login reached `useless-os login:`, and `root`, `useless` and `debian` returned `Login incorrect`. Independent enrolled ISO callers and disk persistence then succeeded only after GRUB `init=/bin/bash`. The 23 Dec amd64 development ISO `sha256:8b1cf9b3d8f7374ba85df4f844e2313d0d0736664e429480be90bb9a5d100ff7` reached GRUB and then reported `file '/live/vmlinuz' not found`. After the builder repair, **PASS** for serial login on the rebuilt Core ARM64 ISO: the first serial connection set a local `operator` password, `operator` logged in, and `useless` stayed locked. **PASS** for independent enrolled ISO callers on that ISO: caller A wrote and read `iso-028.txt`, caller B received `PERMISSION_DENIED`, unauthenticated `/api/status` stayed 401, and a named token received 403. **PASS** for a file kept across restart of a copy of the rebuilt Core ARM disk: caller A wrote `persist-028.txt`, a restart kept authentication and the file, caller B remained denied, and serial login still worked. No GRUB edit was used. **PASS** for x86-64 EFI on this ARM Mac under QEMU TCG: the rebuilt Core amd64 ISO loaded `/live/vmlinuz`, returned hello 200, the agent card 200 and unauthenticated `/api/status` 401, and serial `operator` login succeeded. Earlier physical Pi boot remains **BLOCKED** because no Pi was attached. Earlier QEMU `raspi3b` and `raspi4b` runs of the 23 Dec development image `sha256:72c6a0253e0cd732189f1069d4279f020ae6615e2ab089a95c1ecb59c9d071e7` produced no serial output. |
| Private bind, TLS forwarding and restart | **PASS** for the named bench container on `127.0.0.1:64331`: unauthenticated refusal, restart, and caller A still reading `report-27.txt`. **PASS** for `enroll --revoke` on named bench `015c90d` at `127.0.0.1:18794`: two callers enrolled, revoke made caller A 401, caller B stayed 200, and unauthenticated `/api/status` stayed 401. The earlier `75866d2` container on `127.0.0.1:64229` recorded revoke then 401. **PASS** for host TLS forwarding on `e42afda`: a disposable Development home stayed on `127.0.0.1:18795` HTTP, a local reverse proxy terminated a self-signed certificate on `127.0.0.1:8443`, hello and the agent card returned 200, unauthenticated `/api/status` returned 401, a named token reached `/a2c/tools`, and the named token still received 403 on `/api/status`. An unenrolled loopback home forwarded the same way still returned 200 on `/api/status`, so the proxy did not switch authentication on. Named `015c90d` images were not used for this TLS check. |
| OpenClaw peer trial | **PASS** on a disposable Development stub home. OpenClaw `2026.12.19` sent an A2A message to peer `useless` at `POST /a2a`. Useless OS completed task `task-4dcb0c2d415b8503` with `stub heard: What can you do?`. Unauthenticated `/a2a` returned 401. No Groq key was used. Named `015c90d` images were not used. |
| Physical Pi boot | **OPTIONAL** · Later. No Pi was attached. Earlier physical boot remains **BLOCKED**. QEMU `raspi3b` and `raspi4b` are not a hardware proof. |
| Named hardware target | **OPTIONAL** · Later. QEMU ARM64 and x86-64 boots are recorded. No physical or named hardware target is claimed. |
| Seven days on one device | **OPTIONAL** · Later. The soak command still produces a plan. An actual week on one named device was not run. |

Both [publishing paths](IMAGE.md#verify-what-was-packaged) check the combined artifact set against a revision. Keep the actual build manifests and assembly checks with each release. Unit tests cover the checker itself.

### Independent review

**OPTIONAL** · Later. An independent reviewer should see a normal investigation, a policy refusal and an interrupted task on the intended build. Include the actor, effect, output, recovery decision and any operator intervention.

### Customer evidence

**OPTIONAL** · Later. The founder should use the [five-developer worksheet](PILOT.md) to record baseline time, time to a checked result, support time, repeat use and whether anyone chooses paid continuation. Leave missing observations blank.

## Human checks

Record routine intervention as a failure of independent operation even if the final report was correct. Keep contradictory findings. Report which facts came from a person, a model, the retrieved file and the runtime's own records.

## Recording another run

Keep earlier observations under their original revisions. Add a separate entry for a new run with the commit, local changes, boot hash, device, profile, provider, model and scoring rules. Record any interruptions or operator help. The [evaluation guide](EVALUATION.md#5-read-the-results) explains how to interpret a saved run. Keep credentials and private logs out of this page.

Live model evaluation runs independently of the experimental Core release. A later passing result applies to the configuration recorded with that run. The [Core artifact checks](IMAGE.md#verify-what-was-packaged) apply to the release itself.

## Evaluator and documentation verification

These host checks cover the benchmark runner, documentation, and release manifest validation. See [live model results](#live-model) for device runs.

| Check | Result |
| --- | --- |
| Python 3.13.2 bench, client, release-manifest and docs tests | **PASS** on this Mac after the report-scoring follow-up. 97 `test_bench_eval.py` tests, 118 `test_bench*.py` tests, 12 client tests, 11 docs tests and 9 release-manifest tests. Denial cases require a JSON reply with `outcome` `denied` and the matching `action`. Duplicate JSON keys do not pass. The runtime `cwd` file is not an extra path. Report cases accept colon or heading fields. A heading report with the expected cause can pass. The scorer rejects duplicate fields and labels embedded in prose. It checks the expected observations in the evidence field and validates required language codes. A heading report that names the evidence and then calls the cause unknown fails. |
| Documentation checker and dry runs | **PASS** for `scripts/check_docs.py` and the client, evaluator and soak dry runs. |
| `cargo build --locked`, fmt and Clippy | **PASS** in the independent review of `6df1914` using `~/.cargo/bin/cargo`. This follow-up did not change Rust. |
| `cargo test --locked --no-fail-fast` | **PASS** after `6df1914` on this Mac: lib 89, runtime 121, web 29. An earlier run failed once on `f26_named_a2c_discovers_and_rehearses` (`http 127.0.0.1:64262 returned no body`); isolated, serial and later locked reruns passed. |
| Python 3.12 | **UNRUN**. `python3.12` is not installed. |
| Live 80-case evaluation | See the [model trial on `a8bb009`](#live-model) for the original first-attempt results. |
| Docker/ISO/Pi, soak, publication | **UNRUN**. |
