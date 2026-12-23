# Release readiness

This report is for the current working tree, not for a published tag. It does not edit version numbers, tag, publish, or declare a score.

**Decision: HOLD.** Critical live, device, review, and customer evidence is missing.

A development build can still be evaluated in isolation. A pilot is a separate founder-run check. A supported release needs the missing evidence below.

## Candidate

| Field | Value |
|---|---|
| Date | 2026-12-23 |
| Commit | `a6982d3` plus a dirty working tree |
| Package version in tree | unchanged |
| Smallest supported profile | none claimed. Bench files exist; a signed bench image is UNRUN |
| Smallest supported hardware | none claimed. No current-tree device boot is recorded here |
| Hosted CI | UNRUN |

## Evidence classes

### Code

| Check | Result | Owner | Method |
|---|---|---|---|
| `cargo fmt --all -- --check` | PASS | repository maintainer | rerun on this revision |
| `cargo clippy --locked --all-targets -- -D warnings` | PASS | repository maintainer | rerun on this revision |
| `cargo test --locked --no-fail-fast` | PASS. 83 unit, 101 runtime, 29 web | repository maintainer | rerun the locked suite on this revision |
| Python soak tests | PASS. Included in 35 bench tests | repository maintainer | `python3 -m unittest discover -s tests -p 'test_bench_soak.py'` |
| Python manifest tests | PASS. 6 tests | repository maintainer | `python3 -m unittest discover -s tests -p 'test_release_manifest.py'` |
| Bench verifier tests | PASS. 19 tests | repository maintainer | `python3 -m unittest discover -s tests -p 'test_bench_eval.py'` |
| Demo client tests and dry run | PASS for unit tests and dry run. Live model UNRUN | repository maintainer | `python3 -m unittest discover -s tests -p 'test_bench_client.py'` and `python3 examples/bench/client.py --dry-run` |
| Eval dry run | PASS for schema and file checks. 100 cases. Live model UNRUN | repository maintainer | `python3 scripts/bench_eval.py --dry-run` |
| Soak unit tests and dry run | PASS. Device soak UNRUN | repository maintainer | `python3 -m unittest discover -s tests -p 'test_bench_soak.py'` |
| Manifest unit tests | PASS. 6 tests | repository maintainer | `python3 -m unittest discover -s tests -p 'test_release_manifest.py'` |
| Hosted check workflow | UNRUN | repository maintainer | run `.github/workflows/check.yml` on Linux and macOS for this revision |

### Live model

| Check | Result | Owner | Method |
|---|---|---|---|
| Local Qwen bench investigation | UNRUN | device operator | boot a signed appliance with the pinned GGUF and retrieve a report file |
| 100-case live suite | UNRUN | device operator | run `scripts/bench_eval.py --live` only after the runner exists |
| Cold start recorded separately | UNRUN | device operator | time first model-ready on the named image |

A stub or dry run is not a live-model pass.

### Device

| Check | Result | Owner | Method |
|---|---|---|---|
| Current-tree Docker rebuild | UNRUN | image builder | build with the pinned GGUF in an isolated environment |
| Current-tree ARM64 ISO boot | UNRUN | image builder | boot the rebuilt ISO and confirm hello plus auth |
| x86_64 ISO boot | UNRUN | image builder | boot the x86_64 ISO on named hardware |
| Raspberry Pi boot | UNRUN | image builder | flash and boot a Pi 4 or Pi 5 |
| Seven-day soak | UNRUN | device operator | run `scripts/bench_soak.py` on one designated device. A fixture clock is not a device run |
| Private bind and loopback TLS auth | UNRUN | device operator | confirm authentication behind the terminator on the named image |

### Independent review

| Check | Result | Owner | Method |
|---|---|---|---|
| Normal run, refusal, and interrupted task | UNRUN | independent reviewer | review the intended hardware, image, model, policy, and revision |
| Isolation and recovery | UNRUN | independent reviewer | inspect evidence without relying on the author's summary |

### Customer evidence

| Check | Result | Owner | Method |
|---|---|---|---|
| Five-developer pilot | UNRUN | founder | follow [Pilot](PILOT.md). Keep unobserved outcomes blank |
| Repeat use and paid continuation | UNRUN | founder | record only observed outcomes |

## Human checks

Independently review a normal run, a refusal, and an interrupted task using the intended hardware, image, model, policy, and revision. Check isolation and recovery evidence. Record any routine task that forced someone to intervene as a failed autonomy test.

Those reviews are UNRUN for this revision.

## Next missing evidence

The next missing piece is hosted CI on this revision, owned by the repository maintainer. After that, a named-device live model investigation is the next field check, owned by the device operator.

Until those exist, keep the status at HOLD.
