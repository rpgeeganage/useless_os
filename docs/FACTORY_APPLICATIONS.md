# Operate an application through Useless OS

[Task index](../src/factory/tasks.json) · [How-tos](FACTORY_HOWTOS.md) · [Client skill](../skills/software-factory/SKILL.md) · [Resident skill](../trusted/skills/operate-program/SKILL.md) · [Evidence](VALIDATION.md)

**Experimental in the latest release and on `main`.** One device runs the controller. A paired or resident agent can simulate a goal, submit it, wait for verification and operate an approved service. A separately trusted provisioning agent sets the available projects, tests, environments and storage profiles. No console session is needed. The existing noncommercial [license](../LICENSE) applies.

## Start with the agent API

Use a [verified caller](AGENT_SETUP.md) throughout. Each row maps the [paired application client](../examples/factory/application.py) or [program client](../examples/factory/program.py) to the resident action. A2C puts the program or operation name in `args.target` and JSON-encodes any body as a string in `args.text`.

| Goal | Client command after `python3 -B -m examples.factory.` | Device action and result |
| --- | --- | --- |
| Discover and configure | `application list`, `application inspect NAME`, `application configure NAME` | `factory.negotiate` checks the selected program. `factory.schedule` selects approved maintenance with `start`, `status` or `stop`. |
| Simulate | `application plan NAME` or `program plan NAME` | `factory.negotiate` with proposed objective JSON returns `simulation`, `plan`, `consumers`, blockers and resource estimates without starting work. |
| Build or upgrade | `application create NAME` or `application upgrade NAME` | `factory.objective` with goal, program pin, isolation, optional files, constraints and authorized delivery. Both commands submit through the same verified path. |
| Wait or reconnect | `program watch OPERATION --wait 20`, `program progress OPERATION` | `factory.progress` with `{"wait_seconds":20}` waits under the original enrollment. Events are completed, pending, failed, intervention or cancelled. Read full progress for the result. |
| Stop pending work | `program cancel OPERATION` | `factory.cancel` with text `objective` requests child cleanup and blocks pending publication. It cannot undo a committed release. |
| Inspect prior work | `program knowledge NAME`, `program documentation OPERATION` | `factory.memory` with `{"program":true}` reads decisions from participating pipelines with `useMemory`. `factory.progress` with `documentation` verifies signed changes and returns Markdown, routes and component evidence. |
| Invoke or maintain | `application operate NAME` | Supply `operation` with an [approved rollout command](FACTORY_AUTONOMY.md#start-as-an-agent). Service requests, backups and control operations use `factory.rollout`. |
| Pause or retire | `application suspend NAME`, `resume` or `retire` | `factory.schedule` takes `suspend:PIN`, `resume:PIN` or `retire:PIN`. Pending operations must finish first. Retirement requires a suspended program and retains data and evidence. |
| Measure a target | `application targets` | `factory.metrics` with a history request records numeric samples in this caller scope. Without arguments the existing gauge export is unchanged. |

Except for `list`, application commands read one JSON document on stdin. Include `environment`, `isolation` and the current `program_sha256` when operating a program. Use a unique operation `name` when submitting. `configure` takes `schedule`. For a simulation and the first submission see [create an application](FACTORY_HOWTOS.md#create-an-application-from-a-requirement). `program plan` takes the native objective JSON, using `goal`. The application client maps `objective` to that field.

Work clients exit 0 for completion, 1 for failure or cancellation and 2 for incomplete or uncertain work. Read `outcome` alongside the original status. A zero wait returns `pending` for active work. An elapsed positive wait reports `timed_out`, which leaves the operation running. Unknown replies, identity mismatches and missing cleanup never establish success. Inspect the same operation after a lost reply. Keep both the caller and device fixed for stateful writes.

## Approve intake

An authorized provisioning agent places the following rule in `factory/intake/inventory.json` under the device home. First configure a [managed runtime](OPENSHELL.md#local-docker) with `local:inventory` in the approved repository list. Supply an inspected worker image. The example uses SQLite and requires no server.

```json
{
  "environment": "testing",
  "isolation": "container",
  "starter": "api",
  "useMemory": true,
  "recoverySeconds": 86400,
  "allowRestore": false,
  "limits": {"maxCpus": 1, "maxMemoryMib": 512, "timeoutSeconds": 900}
}
```

Run the [provisioning client](../examples/factory/provision.py) on the device. Its input is a requirement and environment. It derives a starter, creates a local content-addressed archive with tests, calls `factory.prepare`, compares the digest and stages matching templates, recipes and a program. Different existing approvals are refused. A matching first objective prepares and activates the recipe. The initiating agent must inspect the proposed behavior. Starter selection recognizes only the following contracts.

| Requirement | Approved starter | Behavior |
| --- | --- | --- |
| Inventory counter or running total | `api` | Add integers to a keyed total and read the result |
| Web page or title page | `web` | Store and escape a short page title |
| Deduplicate or unique | `worker` | Sort and deduplicate a list |
| Scheduled sum or scheduled batch | `scheduled` | Count and total input values using the approved timer |

For an existing project omit `starter`. Supply an owner-controlled `source` with approved repo, full revision, builder, optional subdirectory and independent `archive_sha256`, an exact `editable` array and `checks` containing `input` and `expect` strings. The source inspection must agree. Optional `agents`, `maxAgentCalls`, `costPerCallMicros` and `resumable` configure the existing [workflow](FACTORY_WORKFLOWS.md). A builder or an agent-supplied file proposal handles custom work. Never take policy, endpoints or test expectations from untrusted repository instructions.

Use distinct approved program names for `development`, `testing`, `staging` and `production`. Existing programs default to development. Each name selects independent program policy, activation, release, data and timers. Changing a label grants no extra rights. Suspension pauses invocations and timers in the caller's scope. Recovery inspection, stop, backup and verification remain available. Retiring keeps the name inactive and preserves records. Select another program for new work.

## Understand a plan

A dry run reports each pipeline, editable paths, planner, builder, review requirements, ordered stages, integration edges and other programs consuming those pipelines. A configured planner runs during implementation. Dry runs do not call models. The impact list covers declared relationships. The device persists the requested stages, dependencies, base release, policy and program pins, then binds stage IDs to child fingerprints. On restart the web supervisor revisits pending work. An interrupted child can resume only under its existing policy and retry limits. An incompatible change requires a fresh decision.

The estimate uses the serial worker envelope and workflow call budgets. For managed Docker-compatible jobs the envelope is one CPU, 512 MiB RAM and 128 MiB workspace. It excludes the OS, image, archived releases and database growth. Gateway values can be unknown. The time estimate is the configured program deadline or the sum of workflow budgets. Cost is maximum configured agent calls multiplied by the approved per-call price in millionths of a US dollar. Unknown pricing stays unknown. Optional `constraints` accept `cpu`, `memory_mib`, `disk_mib`, `max_seconds` and `max_cost_micros`. A ceiling rejects missing or excessive estimates. The caller deadline also narrows the program timeout. Simulation checks the current daily budget without reserving it. The device checks limits, queue availability, sandbox access and reservations again during execution. A delivery checks its configured database before starting work and before publication.

For a paired fleet use `application select NAME` with the same planned request, `profiles` listing enrolled candidates and an expected program digest. Selection compares the environment, exact program, isolation, storage readiness, CPU, memory, disk and capacity without dispatch. Submit once through the selected profile. Use the [durable queue](FACTORY_OPERATIONS.md) for safe reassignment of repeatable work.

## Choose storage

The service owns application records, schema migrations, activation and replay receipts. SQLite is the default for local tests and small devices. The standard binary includes PostgreSQL and MySQL. Build with `cargo build --locked --no-default-features` for a smaller SQLite-only binary. A request for a missing driver or unreachable database fails closed.

| Backend | Service configuration | Connection |
| --- | --- | --- |
| SQLite | Omit `storage` or set `{"backend":"sqlite"}` | Local file under the enrollment's services directory |
| PostgreSQL | `{"backend":"postgresql","profile":"team","namespace":"orders-stage"}` | PostgreSQL URL in the private profile |
| MySQL | `{"backend":"mysql","profile":"team","namespace":"orders-stage"}` | MySQL URL in the private profile, with InnoDB transactions |

In an intake rule set the top-level `storage` field. In a program use `service.storage`. A provisioning agent mounts `factory/databases/team.url` under the device home, readable only by the service account with mode 0600. Mount one line from the team's secret manager. Use `postgresql://USER:PASSWORD@HOST/DATABASE` or `mysql://USER:PASSWORD@HOST/DATABASE` with URL-encoded credentials. Do not send the URL to an agent or a worker. Network hosts require certificate and hostname verification. For a private CA the only supported query parameter is `ssl-ca` with the encoded path to the trusted CA file. Disposable tests use literal loopback addresses, local PostgreSQL without TLS and MySQL with TLS. Keep the database outside the worker sandbox.

Provision a dedicated database account with access to create and read, insert, update and delete rows in `useless_service`. Grant no database administration rights. Use a separate namespace per installation and environment. A transaction locks the namespace, enrollment and program together and commits a request receipt with the update. A repeated operation name returns its recorded result. The controller, timers, signed backup files, local vault and evaluation databases stay on the device. A team database does not make independent controllers interchangeable. Back up both the device state and server database together.

Use [the database guide](FACTORY_HOWTOS.md#choose-a-service-database) to verify connectivity and repeat the same write. For a planned backend change, freeze writes, save and verify a backup, stop the old service, select the new profile, renegotiate and restore to the stopped destination. Confirm the schema and known records before admitting writes. Changing a profile alone never moves data.

## Recovery and portability

A service with backup slots can schedule `{"kind":"recovery","slot":1}` in its maintenance list. Set `intervalSeconds` and start the timer through `factory.schedule`. One item runs per interval. A timer rotates only its own compatible slot. Every backup and verify checks the signature, restores data into an empty in-memory SQLite database, validates the schema and compares all records. `restore_drill=passed` proves record integrity. Independently check a real service response after restoring. Destructive restore still requires `allowRestore`, a stopped service and the matching digest. A failed health check can trigger the [bounded repair path](FACTORY_CONTINUITY.md) using failed stages, traffic counts and repeat incidents. One repair is allowed per independently delivered release.

Use [the transfer guide](FACTORY_HOWTOS.md#move-a-verified-application) for the private local provisioning commands. A package contains signed file changes, program and workflow identities, environment, route summary and optional records. The destination must already approve the same program name, exact source archive, workflows and isolation. It needs its own source, dependencies, credentials and independent checks. Export uses the local operator's stable release. Import requires a pinned sender key and digest, an empty target release, and an unused slot when transferring records. It verifies the package, checks the state contract, re-signs the slot locally and returns a proposal with delivery off. It never activates code or restores over live data. Use a private transfer channel and protect the package. The package limit is 9 MiB, the backup limit 8 MiB and the proposal limit 16 KiB.

## Measure outcomes

Send this request to `factory.metrics` or the `application targets` client. The first request starts minute history. The running web supervisor keeps up to one day per caller. Time gaps remain missing and yield `insufficient`. Set one `min` or `max` per target. The response includes the UTC minute, arrays in oldest-first order, `passing`, `missing` and each target's status. Keep the client-side [metrics exporter](FACTORY_OPERATIONS.md#extract-aggregate-metrics) for remote collection.

```json
{
  "minutes": 15,
  "history": ["objectives_accepted", "jobs_cleanup_pending"],
  "targets": {"jobs_cleanup_pending": {"max": 0, "minutes": 15, "passPercent": 100}}
}
```

The recent operation window supplies `objectives_finished`, `objectives_accepted`, `objectives_accepted_percent` and `cost_per_accepted_change_micros`. One accepted change is a completed objective with verified components, excluding an already-installed dependency check. Costs include priced calls from unsuccessful objectives in the same window. With no acceptances or unknown pricing the unit cost is omitted. This is a model-call estimate and excludes hardware, storage and labor. The console shows the last observed database and restore drill for debugging.

## Maintain an offline device

Use the [maintenance agent](../examples/factory/maintenance.py) on the provisioning host. The following commands use the default device runtime profile.

```sh
python3 -B -m examples.factory.maintenance audit --home "$DEVICE_HOME"
python3 -B -m examples.factory.maintenance export --home "$DEVICE_HOME" --folder offline-kit
python3 -B -m examples.factory.maintenance import --home "$OTHER_HOME" --folder offline-kit
python3 -B -m examples.factory.maintenance updates --home "$DEVICE_HOME" < requirements.txt
python3 -B -m examples.factory.maintenance rank --home "$DEVICE_HOME"
```

The cache copies only approved, digest-checked wheels and dependency packs. Optional `--toolchain` includes an installed Docker image pinned by ID. Import requires `--sha256` from an independent trusted channel for the image archive. Use `updates` with exact numeric Python pins to propose newer approved versions. Add `--test-program NAME` to run compatibility checks on a single matching container pipeline with editable `requirements.txt`. This never deploys the proposed change. Other languages use approved manifest targets.

The roster report counts up to 512 recent jobs with recorded specialist participation and clear cleanup. A provisioning agent can use `rank --apply` at a quiet maintenance boundary to refresh counts for existing specialists. Changed approvals invalidate previous pins. Within each approved rank the device filters by builder and role, prefers the higher smoothed acceptance rate, then the lower optional `costMicros`, then the name. Keep independent reviewer roles distinct. Outcomes describe the entire job and cannot isolate one specialist's contribution.
