# Run code and build workers in a managed sandbox

[Software factory](SOFTWARE_FACTORY.md) · [Agent instructions](../skills/agent-deployment/SKILL.md) · [Policy](POLICY.md) · [Test worker](../examples/factory/worker/worker.py)

**Experimental in the latest release and on `main`.** The resident agent and paired agents can request a disposable job. Use [`factory.execute`](FACTORY_WORKFLOWS.md) for verified changes, `factory.solve` for a small Python goal with tests, `factory.submit` for a Python, Make, Rust, Go or Node.js project and `sandbox.run` for direct Python when the device enables it. Useless OS manages the environment on **Docker, OpenShell, gVisor or Kata**. They share the job API. Each request selects one approved runtime. The agent receives no gateway credentials, Docker access or host shell.

Use the project path for a repository containing a Python worker or a Makefile with the [worker contract](#worker-contract). For a role defined by instructions, use [a skill file](SOFTWARE_FACTORY.md#define-a-role). For a small device without a sandbox runtime, consider a [reviewed native worker](SOFTWARE_FACTORY.md#prepare-a-device-catalog). Switching to native execution requires a separate, explicit selection.

## Agent workflow

Discover `agent.sandbox` and `agent.factory` with `GET /a2c/tools`. Confirm the required actions for this enrollment. Call `sandbox.status` without a target. Look for `connected`, which checks the CLI and the local Linux engine or authenticated OpenShell gateway. Copy the reported `backend` into project requests. For Docker, gVisor and Kata this probe also inspects the local image. A successful create proves the engine can actually provision the image.

For one task, follow [Delegate one job](SOFTWARE_FACTORY.md#delegate-one-job). Use a fresh target, wait for `factory.status` and check output and cleanup. The device handles the full lifecycle. For Python snippets, require `inline_python` in the status response. Inline execution is disabled by default. In the resident agent, these separate turns request a calculation and then inspect the job.

```text
do sandbox.run answer-demo {"python":"print(6 * 7)","expect":"42"}
do factory.status answer-demo
```

### Keep a worker for repeated tasks

For explicit control over installation and teardown, use A2C or the direct CLI. The same `target` names the project throughout the workflow. Use `log-reviewer` in this example. Send each request to `POST /a2c` with the caller’s bearer credential. Generate a fresh `tool_call_id` for each step. Retry an identical request with its original session and call ID only to recover the saved outcome. Allow six minutes for a large build. If a request times out, check `sandbox.status` before initiating further work.

```json
{"type":"ACTION","session_id":"review","tool_call_id":"check-device","tool":"sandbox.status","args":{}}
```

The source object for the example below points to this repository. Copy `backend` from `sandbox.status` verbatim (`docker`, `openshell`, `gvisor` or `kata`). Replace the revision placeholder with the full lowercase Git object ID from a checkout containing the example. Send the serialized object in `args.text` where the table says **source**.

```json
{
  "repo": "https://github.com/rpgeeganage/useless_os",
  "revision": "<full Git commit ID>",
  "backend": "openshell",
  "build": "python",
  "subdir": "examples/factory/worker"
}
```

| Tool | Arguments | Expected result and next decision |
| --- | --- | --- |
| `factory.plan` | Name and source | `sandbox_required` for a new project. Stop on missing approval. |
| `sandbox.create` | Name only | `created`. The device chooses a fresh sandbox ID, image and policy. |
| `factory.build` | Name and source | `built`. Save `source_sha256` with the revision. |
| `factory.test` | Name only | `passed` permits installation. `failed` blocks it. Inspect the output and remove the failed environment. |
| `factory.install` | Name and the identical source | `installed` binds the name to this tested sandbox. |
| `factory.run` | Name and task text | `completed` plus output, or `failed` with a reason. Verify the actual deliverable. |
| `sandbox.status` | Name only | Live sandbox readiness, project, last build phase and source digest. Omit the name to list this caller’s records. |
| `factory.remove` | Name only | `removed` forgets the installation. Skip if installation never succeeded. |
| `sandbox.remove` | Name only | `removed` confirms cleanup. On `removing` check again with a fresh call ID until confirmed. |

Check both the protocol status and the JSON inside `output`. A delivered error report is a successful transport result. This is an example task for the installed worker.

```json
{"type":"ACTION","session_id":"review","tool_call_id":"run-log","tool":"factory.run","args":{"target":"log-reviewer","text":"FAIL: test_total\nRan 3 tests in 0.1s\n"}}
```

Parse the worker output. Expect `{"tests_run":3,"failures":["test_total"]}`. The worker’s own tests pass before it reads this deliberately failing log. The two outcomes describe different things.

## Worker contract

| Builder | Build | Test | Task entry point |
| --- | --- | --- | --- |
| `python` | Compile the Python sources | Discover `unittest` tests from the selected directory. Require `worker.py` and at least one executed test. | `python3 -E -s worker.py` |
| `make` | `make build` | `make test` must succeed and produce an executable file named `worker`. | `./worker` |
| [`rust`](../examples/factory/projects/rust) | `cargo build --frozen -j1 --bin worker` | `cargo test --frozen -j1` with a committed lockfile | `./target/debug/worker` |
| [`go`](../examples/factory/projects/go) | `go build -p=1 -buildvcs=false -o worker .` | `go test -p=1 -count=1 ./...` with local toolchain, module proxy and cgo disabled | `./worker` |
| [`node`](../examples/factory/projects/node) | `node --check worker.js` | `node --test test_worker.js` | `node worker.js` |

[Run all five examples offline](FACTORY_HOWTOS.md#build-a-project-offline) using the optional `toolchains` image target. `sandbox.status.build` lists supported contracts. It cannot confirm which tools are installed in your image. Every project needs Python for preparation. Rust inventory parsing needs Python with `tomllib`. Use small projects that fit the sandbox limits. No package installation happens during a job.

Task text arrives on standard input. Return text or JSON on standard output. Successful tasks return UTF-8 stdout. Build and test logs and failed commands can include stderr. Output is bounded to 32 KiB. Input is bounded to 16 KiB. An exit code alone cannot establish correctness. Keep secrets out of logs and treat worker output as untrusted data.

Use the optional `subdir` for a monorepo. The build image must already contain the needed dependencies. The OpenShell [managed policy](../src/factory/policy.yaml) requires Landlock, limits writable paths to the working directory, temporary storage and the null device, and grants no outbound network rules. Source is unpacked inside the sandbox. Dependencies that normally come from the network must be vendored or included in a reviewed image.

## Prepare the device

For [per-job isolation](ISOLATION.md), check `factory.onboard` with the desired requirement. [Live runtime results](VALIDATION.md) distinguish readiness from actual execution.

Select the runtime in `factory/runtime.json` under the device state directory. Keep the file outside caller workspaces and writable only by maintainers. The service never installs a daemon, opens a port or switches to a different backend on failure. If this file is absent, existing OpenShell devices can continue using `factory/openshell.json`. An invalid new configuration stops execution. Retire existing installations before changing the runtime or approved sources. The device checks the profile at job stages and binds the sandbox to its original configuration.

| Choose | Prerequisite | What runs on the device |
| --- | --- | --- |
| Local Docker | Trusted Linux engine, local Unix socket and preloaded image | The service calls Docker directly. Builds use the local machine’s resources. |
| [gVisor](#gvisor) | A Linux Docker engine with runsc registered | The device checks the registration and selected runtime. Live validation is pending. |
| [Kata](#kata-microvms) | Large host with an operator-configured Kata runtime in Docker | The device requires the named runtime and checks the created sandbox. Live validation is pending. |
| OpenShell | Authenticated gateway and compatible compute driver | The service calls the OpenShell CLI. The gateway can run elsewhere. |

### Local Docker

Install the Docker CLI separately. Give only the trusted service account access to the intended daemon. Treat access to a rootful Docker socket as host administration. Prefer a dedicated rootless engine with working resource controls. Keep daemon access out of agent workspaces and workers. A shared kernel is unsuitable as a tenant isolation guarantee.

```json
{
  "backend": "docker",
  "image": "useless-worker:local",
  "repositories": ["local:logs"],
  "inline_python": false,
  "generate_python": false
}
```

The optional `gateway` field accepts an absolute local socket path such as `/run/user/1000/docker.sock`. It defaults to `/var/run/docker.sock`. The service does not use the operator’s Docker Desktop context. Build the reviewed [example image](../examples/factory/Dockerfile) and verify it on **that engine** as the service user. Replace the socket path for rootless Docker.

```sh
docker --host unix:///var/run/docker.sock build -t useless-worker:local -f examples/factory/Dockerfile examples/factory
docker --host unix:///var/run/docker.sock image inspect useless-worker:local
```

The adapter resolves the image locally and starts it by image ID. It rejects declared image volumes and never pulls during a job. Include `/bin/sleep`, GNU `dd`, `tar`, the requested toolchain and dependencies in the image. Use a reviewed immutable image reference for repeatable runs.

The fixed [container profile](../src/factory/docker.rs) requests UID/GID 1000, no network, a read-only root, dropped capabilities, no privilege escalation, 96 processes, one CPU and 512 MiB of memory. Private writable memory filesystems provide 128 MiB at `/workspace` and 64 MiB at `/tmp`. There are no host bind mounts. A container that fails the profile or identity check cannot run a task. Check the engine’s resource controls on the target machine.

### gVisor

The experimental gVisor adapter selects `runsc` through a local Linux Docker engine. A maintainer reviews the [gVisor Docker setup](https://gvisor.dev/docs/user_guide/quick_start/docker/) separately and preloads a compatible image. Put a profile like this in `factory/runtimes/gvisor.json`. Use an approved local image and source.

```json
{"backend":"gvisor","image":"useless-worker:local","repositories":["local:refunds"],"inline_python":true}
```

Keep inline Python off unless it is authorized. Ask `factory.onboard` for `runtime` with `{"isolation":"gvisor"}` and pass the same requirement on the job. The device checks that the registered runtime path ends in `runsc`, requests `--runtime=runsc` and checks the selected runtime in the container metadata. Failure returns `gvisor_runtime_unavailable` or `gvisor_runtime_required`. There is no fallback. Registration does not authenticate the runtime binary or prove isolation. [Live conformance](VALIDATION.md#runtime-coverage) is pending.

### Kata microVMs

For an eligible [large host](FEATURES.md), install and validate [Kata with Docker](https://github.com/kata-containers/kata-containers/blob/main/docs/how-to/how-to-use-kata-with-docker.md) independently. Use a trusted engine with the `kata` runtime registered to the Kata shim. Confirm virtualization support on the host. Select the same image requirements as Docker and set the backend explicitly.

```json
{"backend":"kata","image":"useless-worker:local","repositories":["local:refunds"]}
```

Require `sandbox.status` to return `backend` equal to `kata`, `status` equal to `connected` and `jobs_eligible` true. The adapter checks the engine registration, explicitly requests `--runtime=kata` and inspects the resulting container runtime and isolation settings. `kata_runtime_unavailable` or `kata_runtime_required` blocks work. The device never retries on ordinary Docker or the host. This relies on the administrator’s runtime mapping. An engine probe alone cannot prove VM isolation.

Run `python3 -B scripts/workflow_smoke.py --backend kata --image useless-worker:local` on the intended host and verify VM creation and teardown with its administrator. The current validation covers missing-runtime refusal and configuration checks. Actual microVM boot remains unverified.

### OpenShell gateway

1. Follow the [OpenShell installation guide](https://docs.nvidia.com/openshell/latest/about/installation/) for the gateway host. Install a compatible CLI on the Useless OS device. Check that a compute driver is installed alongside the gateway. The tested Docker backend needs a supported Docker Engine. Use a dedicated gateway registration for the service account. Check `openshell --gateway openshell status -o json` as that account. Require an authenticated HTTPS connection. A gateway on a separate server lets a smaller client avoid running Docker locally.
2. Build the [example image](../examples/factory/Dockerfile) on the gateway’s container engine. The optional Make target includes Make. Choose a uniquely named image, preferably a reviewed immutable image reference for persistent use.
3. Place `runtime.json` in `factory/` under the device state directory, outside all caller workspaces. Set `gateway` to the registered name and `image` to the image the gateway can access. Only device maintainers should change this file. A change invalidates existing builds. Remove and recreate them.

```sh
docker build -t useless-worker:local -f examples/factory/Dockerfile examples/factory
docker build --target make -t useless-make:local -f examples/factory/Dockerfile examples/factory
```

```json
{
  "backend": "openshell",
  "gateway": "openshell",
  "image": "useless-worker:local",
  "inline_python": false,
  "generate_python": false,
  "repositories": ["https://github.com/rpgeeganage/useless_os", "local:logs"]
}
```

The OpenShell adapter calls the CLI directly. OpenShell also offers [experimental MCP tools](https://docs.nvidia.com/openshell/latest/how-it-works/sandboxes/mcp-tools). They are optional here. Attach no credential providers or host mounts to the build image. Never give an agent access to the gateway’s Docker socket.

### Enable jobs and monitoring

Use [Factory in the console](GUIDE.md#monitor-the-factory) or `useless do factory.monitor` for registrations and job timing. Choose **Check runtime** for a live probe. Add [dashboard links](GUIDE.md#connect-dashboards) for any web-based runtime or metrics UI you operate.

For supplied Node.js, Rust or Go, [select the permitted languages](SANDBOX_JOBS.md). Reusable sessions require a Docker-family profile, explicit permission and both time and use limits. Project testing and disposable jobs support the configured adapters.

Set `inline_python` to `true` only if the device should accept caller-supplied Python. This permits arbitrary Python **inside a managed sandbox** for every caller with `sandbox.run` and the required lifecycle permissions. It does not use the repository allowlist. Use a reviewed Python image. For a Python-only device the repository list may be empty. Leave the switch off for repository-only devices.

Set `generate_python` and `inline_python` to `true` to enable [model-written workers](SOFTWARE_FACTORY.md#ask-for-an-implementation). This authorizes up to two model calls per job for callers with `factory.solve`. The policy must also permit `sandbox.run` and `mind.ask`. Choose a model and a suitable budget before enabling it. A remote provider receives the goal, tests and any previous draft. `sandbox.status` exposes both flags and `model_mode`. Stub and bare Core devices cannot generate code. They can still run supplied code with the appropriate configuration.

The signed policy must permit the requested job tool, `factory.status`, `sandbox.create` and `sandbox.remove`. Repository jobs also require `factory.build`, `factory.test`, `factory.install`, `factory.run` and `factory.remove`. Include `factory.jobs` and `factory.cancel` for listing, cancellation and recovery. The device checks enrollment and policy between stages and attempts cleanup even after revocation.

### Public and local sources

- **Public GitHub** requires an exact `https://github.com/OWNER/REPO` URL without credentials, suffix, query or fragment. Approving the URL permits builds of any reachable revision in that repository. A maintainer may explicitly use `https://github.com/*` for any public repository. Prefer the narrowest list that covers the intended work. The device needs `curl`, signed `net.fetch` permission and access to `codeload.github.com`. Downloads use HTTPS without credentials or redirects.
- **Local or private Git** uses a trusted checkout. The maintainer selects the revision and stages a compressed Git archive with one top-level directory. No Git credentials enter the sandbox. Use `repo` equal to `local:logs` and the matching revision. This example stages the entire current checkout, so set `subdir` to `examples/factory/worker`.
- Archives may be up to 24 MiB compressed. Git submodules, large file storage, package installation and deployment to another cloud account are outside this workflow.

```sh
set -eu
revision=$(git rev-parse HEAD)
dir="${USELESS_HOME:?set the device state directory}/factory/sources/logs"
mkdir -p "$dir"
git archive --format=tar.gz --prefix=source/ -o "$dir/$revision.tar.gz" "$revision"
```

The service trusts the local maintainer’s binding between the revision and staged bytes. It records the archive digest. The digest identifies the input and does not attest the output.

## Verify a live deployment

From a reviewed checkout with Cargo, Git, Python and the prepared runtime, choose the commands for that runtime. The [smoke test](../scripts/factory_smoke.py) creates an isolated device home, two temporary named callers and fresh sandboxes. It checks project submission, queued cancellation, denied cross-caller access, idempotent replay, installation gates and cleanup. With the Python image it also checks the [reference client](../examples/factory/submit.py), a resident A2A request, a wrong answer and a failing inline test. A scripted loopback model supplies an incorrect draft, then a correct one. Another run fails both attempts. This checks the generation and repair workflow without contacting a model service. Both opt-ins apply only to the temporary device.

```sh
cargo build --locked
# Local Docker
python3 scripts/factory_smoke.py --backend docker --image useless-worker:local
python3 scripts/factory_smoke.py --backend docker --image useless-worker:local --failing
# OpenShell
python3 scripts/factory_smoke.py --gateway openshell --image useless-worker:local
python3 scripts/factory_smoke.py --gateway openshell --image useless-worker:local --failing
python3 scripts/factory_smoke.py --gateway openshell --image useless-make:local --builder make
```

For a published checkout of this project, add `--github "$(git rev-parse HEAD)"` to the first invocation to fetch the example from GitHub. The default run uses a temporary local Git repository. [Recorded verification](CURRENT_STATUS.md#current-main-work) covers both input routes. The failing run deliberately introduces a broken test and requires installation and execution to stay blocked.

## Limits and recovery

- The factory requests one CPU and 512 MiB per managed sandbox. Each enrollment can hold two managed environments. [Hardware and feature flags](FEATURES.md) limit concurrency. Manual changes hold an exclusive lock, while disposable jobs can run concurrently across enrollments. The idle process has a one-hour lifespan. Disposable jobs attempt cleanup automatically. Retire manually created sandboxes explicitly. Registrations alone cannot keep an expired environment running.
- Individual build and test commands have a 90-second remote timeout. Tasks have a 30-second timeout. A timeout may leave work or files in the sandbox. If provisioning, building or testing is interrupted, inspect the state and retire the environment before retrying. Never retry as native code.
- The device checks sandbox identity, readiness and configuration plus the backend’s isolation settings. OpenShell enforces its Landlock policy. Docker uses the container profile above. A runtime administrator controls the actual runtime and may change its state. Each manually installed project reuses its sandbox. Rebuild from a fresh environment for a clean run.
- `backend_mismatch` means the requested project backend differs from `sandbox.status`. `runtime_changed` means the configured profile changed after submission. Check the new profile before requesting another job. On `docker_unavailable`, check the service account’s socket access. On `local_image_required` or `image_lookup_failed`, verify the image with the selected socket and load it before retrying.
- `runtime_not_configured` means the device default is missing. Older builds used `openshell_not_configured`. An unavailable explicit profile returns `isolation_unavailable`. `gateway_unavailable` means the configured gateway did not respond successfully. `provisioning_failed` can indicate a missing driver, unsupported engine, image or policy. Check gateway logs locally. On `sandbox_identity_changed`, stop and reconcile the gateway record before deleting anything.
- The general discovery flag `per_agent_sandbox` stays false. Disposable jobs and managed builds receive a sandbox. Roles and native workers keep their original execution boundaries.
