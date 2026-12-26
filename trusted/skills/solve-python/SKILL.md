---
name: solve-python
description: Implement a small Python worker from a goal with executable tests and an expected answer. Use when the caller needs code written.
---

# Solve a Python task

Ask `factory.onboard` before submission. Use target `solve`. Include any required `isolation` in JSON text and repeat it on the job. Require readiness and the matching backend. Never downgrade a request. `sandbox.status` describes the default only.

For the default check `sandbox.status` for `connected`, `inline_python` and `generate_python` enabled and a working model. Stop on denial or a missing prerequisite. State the task and acceptance criteria. Request missing criteria if the result is ambiguous. Exclude secrets. A remote model may receive the prompt, tests and previous draft.

Ask for `factory.solve` with a fresh lowercase target and JSON text containing `goal`, `tests` using unittest and importing worker, optional `input` for standard input and `expect` for standard output. The device permits one repair in a fresh sandbox. Never weaken the checks to obtain a pass.

Load `check-factory-job`. Inspect the returned `solution` against the goal before recommending reuse. If both attempts fail, report the evidence and stop.
