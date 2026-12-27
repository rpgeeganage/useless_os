# Agent view and device handoff

Checked on 2026-12-27 with Chrome, a local main build, a temporary device and preloaded Docker images. These are scripted checks. Independent onboarding remains [pending](../VALIDATION.md#onboarding-and-reliability).

## What the checks covered

- Opened the [Compare runtimes brief](https://useless-os.github.io/agents/?goal=compare-runtimes&mode=check#brief). Switching back from the human guide originally dropped both the goal and the check-only scope. The updated page preserved both and produced the same brief after switching twice. Automated tests cover all six sandbox goals and the four code examples.
- Checked that all 30 public task records match the device’s skill names and readiness actions. The device had no jobs after these readiness checks.
- Tested three fresh clients with separate temporary profiles. Each requested pairing, received a fixture approval, detected missing runtime and permission settings, then verified the first job after setup and reconnected with clear cleanup. The local fixture took 5.731, 3.613 and 3.584 seconds respectively. That timing includes automated approval.
- A separate paired client ran five jobs. The first calculation and the Node.js, Go and Rust examples returned 42. Supplied Python code adding 12, 7 and 5 returned 24. Each result matched its own expected output and reported clear cleanup. An unavailable isolation requirement stopped before submission.
- On an otherwise empty device, three identical Python multiplication jobs provided three Docker samples. Execution time averaged 908 ms with a p95 of 1,021 ms. The CPU and peak memory distributions also matched the authenticated gauges. Inspecting the results created no new jobs. A second caller saw no jobs or runtime samples. Only one backend was measured, so there is no ranking.

## Reproduce

Use a disposable development environment with an authorized Docker engine and a preloaded [toolchain image](../FACTORY_HOWTOS.md#build-a-project-offline). From the product checkout, run

```sh
cargo build --locked
python3 -B scripts/runtime_conformance.py --backend docker --image "$LOCAL_TOOLCHAIN_IMAGE_ID" --suite first-run --trials 3
```

From a built [website checkout](https://github.com/useless-os/useless-os.github.io#exercise-the-handoff), run

```sh
npm test
python3 -B tests/agent_handoff.py --checkout "$PRODUCT_CHECKOUT" --image "$LOCAL_TOOLCHAIN_IMAGE_ID" --toolchains
```

Add `--public` to use the published catalog. The client compares published examples to fixed local fixtures before running those fixtures. To reproduce the separate three-sample comparison, use a fresh authorized caller for three identical first-job examples, then read `factory.jobs` and `factory.metrics` as that caller. Compare the sample counts, means and p95 values. Timing and resource usage vary by device.

No live gateway, microVM or physical hardware qualification is implied. For evidence from unfamiliar agents use the [independent trial procedure](independent-onboarding.md).
