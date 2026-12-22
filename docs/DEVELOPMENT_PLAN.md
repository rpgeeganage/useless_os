# Development plan

This plan is the working contract for the current Useless OS cut. Update it as the build proceeds. Record actual outcomes, including failed or unrun checks.

## Goal

Ship a CLI-only Useless OS appliance that can be tested in Docker on this Apple Silicon Mac.

The appliance is Debian ARM64 userspace plus the Rust body. It includes a local LLM. The mind talks only through typed actions. Prompt, policy, driver, and model enter only from a trusted signed source.

VMware Fusion and a bootable ISO are out of scope for this cut. Docker Desktop already provides a Linux ARM64 VM. A later cut can boot its own kernel.

## Current baseline

Already true:

- Rust CLI body: `init`, `sign`, `boot`, `status`, `self-model`, `llm-status`, `llm-update`, `console`, `do`
- Owner-signed prompt, policy, and `llm.json`
- Model SHA-256 pin and vault copy
- Driver registry: `stub` and `llama.cpp`
- Fail-closed boot and vault install
- Workspace confinement, guests, audit log
- Host tests in `tests/runtime.rs`
- Debian ARM64 Docker image `useless-os:cli` with Qwen3-4B-Instruct-2507

## Design decisions

1. Test vehicle is Docker, image `useless-os:cli`, platform `linux/arm64`.
2. Base OS is Debian 13. No desktop.
3. Default shipped mind is `Qwen3-4B-Instruct-2507` Q4_K_M GGUF, driven by `llama.cpp`.
4. Host unit tests use a tiny `stub` driver and stub weights so `cargo test` does not need the 2.5 GB model.
5. Drivers are compiled in. This cut registers `stub` and `llama.cpp`. An unknown driver fails closed.
6. The signed bundle covers `prompt.md`, `policy.json`, and `llm.json`. The model file is pinned by SHA-256 inside `llm.json`.
7. Boot copies verified prompt, policy, llm manifest, and model bytes into the vault.
8. The mind may `mind.ask` and `llm.read`. The mind may not change driver or model.
9. The owner updates the LLM with `useless llm-update` after replacing files in the trusted directory and running `sign`. Update fails closed if the signature, hash, driver, or policy check fails. If prompt or policy also changed, update refuses and requires `boot`.
10. Network remains denied for mind actions. The image build may download the model. The running mind may not.

## Work

### 1. Trusted LLM bundle

- Add `trusted/llm.json` and stub weights for host development.
- Extend bundle hashing to `prompt || 0x00 || policy || 0x00 || llm.json`.
- Verify the model path is relative and confined.
- Verify the model hash at `sign`, `boot`, and `llm-update`.

### 2. Driver registry

- Keep driver loading in the body.
- `stub` returns a deterministic reply for tests.
- `llama.cpp` runs `llama-cli` against the vault model.
- Policy lists allowed drivers. The signed manifest must name one of them.

### 3. Runtime and CLI

- Boot loads the selected driver only after verification.
- Add `llm-status`, `llm-update`, and `console`.
- Add mind actions `mind.ask` and `llm.read`.
- Self-model reports driver, model name, and model hash.

### 4. Docker appliance

- Build `useless` and `llama-cli` for `linux/arm64`.
- Copy the cached GGUF into the image and checksum it during the image build. Pin `llama.cpp` to a commit.
- Install Debian CLI userland, the body, the driver binary, trusted files, and the model.
- Entrypoint initializes on first start, boots, and opens the console.
- Document `docker build` and `docker run`.

### 5. Docs and tests

- Cover the new behavior in `HOW_IT_WORKS.md` and the other docs.
- Extend integration tests for model hash, driver deny, `mind.ask`, and `llm-update`.
- Keep earlier boot, workspace, deny, and guest tests passing.

### 6. Validation

- Run `cargo test`.
- Build and boot the Docker image far enough to `init`, `boot`, `llm-status`, and one stub or real `mind.ask`.
- A secondary agent reviews code, docs, tests, and the stated limits.

## Out of scope

- Bootable ISO or kernel
- GUI
- Remote HTTPS trusted source
- Kernel confinement of the mind process
- Real guest agents
- Licensing work

## Status

| Item | State |
|---|---|
| Plan written | Done |
| LLM bundle and drivers | Done. `cargo test` 12/12 passed |
| CLI console and update | Done. Console smoke returned `console-ok` |
| Docker image with model | Built `useless-os:cli`. `llama.cpp` pinned to `e251ff1`. GGUF checksum OK |
| Docs | Updated for this cut |
| `cargo test` | Passed: 12 tests |
| Docker smoke | Passed: `mind.ask` -> `useless-ok`. Workspace symlink and hard link to `owner.key` both denied |
| First Docker `mind.ask` | Failed once: shared `llama-cli` missed `libllama-cli-impl.so`. Fixed with `BUILD_SHARED_LIBS=OFF` |
| First secondary validation | FAIL: workspace symlink leaked `owner.key`. Fixed |
| Second secondary validation | FAIL: stale image and workspace hard link. Hard-link reject added. Image rebuilt |
| Third secondary validation | PASS. Host and rebuilt image deny symlink and hard-link access to `owner.key`. `mind.ask` returned `useless-ok` |

## Next concrete step

Push this cut to GitHub `main`, then add an in-container `llm-update` smoke if the trusted model is replaced.
