---
name: build-worker
description: Build and test an approved repository for one task. Use for a pinned Python, Make, Rust, Go or Node.js worker.
---

# Build a worker

For changes to the repository, load `repair-project`. To run the existing project, check `sandbox.status` for `connected` and the device backend. Use `factory.plan` with a name and the repo to check approval. Stop on denial or a missing revision. Never use a host command.

Ask for `factory.submit` with a fresh lowercase job name in target and serialized JSON in text. Include `source` with `repo`, full lowercase Git `revision`, `backend` copied from status, `build` and optional `subdir`. Include `task` for standard input and `expect` when the expected output is known.

Choose `python` for worker.py with unittest tests. Choose `make` for build and test targets producing an executable called worker. Use `rust` for a locked Cargo binary named worker, `go` for a Go command module or `node` for worker.js with test_worker.js. Confirm the image has the toolchain. Dependencies must already be available offline. Load `check-factory-job` to verify the job, digest and cleanup.
