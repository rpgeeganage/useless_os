# Give an agent its own computer

[Home](../README.md) · [Agent instructions](../SKILL.md) · [Docker](DOCKER.md) · [Permissions](POLICY.md#caller-routes) · [Evaluation](EVAL_API.md)

An external agent can set up a local Core container or use an existing appliance. It generates its credentials on its own machine. **You choose which computer it can use and approve the request locally.** You never have to paste a token or passphrase into a conversation.

Give the agent a trusted checkout of this revision and tell it which operations you authorize. For example, on a client with an existing tunnel you can say

> Read SKILL.md in this checkout. Use the existing computer at http://127.0.0.1:8787 as scout. Verify file access and request evaluation of your own work. Send me the approval instructions, then wait. Do not install anything or change device policy.

For a new computer, explicitly authorize the [local Docker build](../skills/installation/SKILL.md) and give the agent the reviewed Git commit ID. An agent with Docker access can control the host. Keep untrusted agents on a separate client with access only to the device's protected web endpoint.

## Prepare a factory device

The latest release predates the experimental software factory. Use a reviewed build from main for the device and the matching client. If a device is already prepared, skip installation. A resident agent uses its existing authorized session.

1. With permission, [start a development host](../README.md#try-the-development-host) or [build from source](DOCKER.md#build-core). For jobs that run code, have the maintainer [prepare the runtime](OPENSHELL.md#prepare-the-device) and approve only the capabilities needed.
2. For an external agent, [request a workspace](#request-a-workspace) at the independently verified device address. The [first job guide](FACTORY_HOWTOS.md#verify-your-first-job) gives the equivalent factory client steps. Keep the same caller and profile.
3. The owner [approves the request on the device](#approve-on-the-device). Reconnect with the same profile. Never share tokens or passphrases in a chat or on the website.
4. [Verify access](#verify-and-work). Check that the caller can discover `factory.onboard`, then check readiness for the intended task. If the tool is absent, report the missing capability and ask the owner to check the build and policy. A check-only request ends here.

## Prepare an image

Use the [top-level skill](../SKILL.md) from a reviewed checkout containing the guides below. They were added to the client after v0.1.2 and can prepare an older Core release. Keep the client revision and the requested release commit separate. The [device skill pack](SKILLS.md) stays unchanged.

| Ask for | The agent follows | What you get |
| --- | --- | --- |
| A prebuilt live ISO, VM disk, Pi disk or Docker archive | [download-release](../skills/download-release/SKILL.md) | One local Core file checked against its manifest and part hashes |
| A published Docker image | [pull-core](../skills/pull-core/SKILL.md) | A local Core image pinned by GHCR digest, with platform and labels checked |
| A Docker image from source | [build-docker](../skills/build-docker/SKILL.md) | A local Core, Local or bench image at a reviewed commit |
| Bootable files from source | [build-images](../skills/build-images/SKILL.md) | Core or Local EFI ISO and VM disk, or an ARM64 Pi disk |

For a download, try this prompt in the newer checkout.

> Read SKILL.md. Download only the Core ARM64 live ISO from rpgeeganage/useless_os v0.1.2. I expect commit `27e94634ea52e6bbce4450ea54895198a9dcc119`. Check the release metadata, verify the parts and assembled file, then report its path, size and SHA-256. Stop before mounting or booting.

For a build, start with a plan.

> Read SKILL.md. Plan a Core amd64 ISO and VM disk build from this checkout. Show the source commit, Docker tags, disk requirements and privileged steps. Wait for approval before downloading or building.

Downloads use the GitHub CLI and the [offline assembler](../scripts/assemble_core.py). It verifies a single artifact with a 16 GiB limit each for compressed and expanded data. A checksum match establishes agreement with the chosen metadata. Check publisher identity and the expected commit separately. Report boot, persistence and hardware checks only when performed.

The image skills guide the client through existing tools. The `docker` subcommand below still provisions only a fresh Core build from a commit. Running an image requires separate authorization. ISO and Pi builders need privileged Docker on an isolated build host. Physical Pi boot remains unverified.

## Choose the computer

The [client helper](../scripts/agent_setup.py) uses the Python 3.12+ standard library on Linux or macOS. Run it from the checkout root. `plan` checks for the CLI, Git revision, host architecture and a local Docker engine. It creates no device.

```sh
python3 -B scripts/agent_setup.py plan
```

**Existing machine** — Use its operator-supplied HTTPS origin or a private tunnel ending on loopback. The built-in listener uses HTTP. Give the helper just the origin, without a path, credentials or query. It ignores URLs in the card, refuses redirects and requires TLS off loopback. A separate client needs no shell access or volume mounts.

**Fresh Docker computer** — Compare `git rev-parse HEAD` with your chosen full commit before running the build. This example uses profile `scout` on an unused port. Use a separate profile and port for another computer.

```sh
REVISION=$(git rev-parse HEAD)
python3 -B scripts/agent_setup.py docker --profile scout --revision "$REVISION" --port 8787
```

The helper builds [Core](DOCKER.md#build-core) for the local Linux amd64 or arm64 engine from committed inputs. The build needs network access for base images, packages and dependencies. It checks the resulting image ID, revision, architecture, profile and model labels. The Git revision selects the source. Base images and package repositories can change between builds.

Keep the reported image ID, container `useless-scout` and both volumes `useless-scout-home` and `useless-scout-trusted` together. The published port binds to `127.0.0.1`. Repeating the command checks a matching running container. It stops on conflicting resources, a stopped container or unclaimed existing volumes. It never replaces a device. Wait for first boot before connecting.

## Request a workspace

Run on the **agent's machine**. The profile doubles as the requested caller name. Use 1–64 lowercase ASCII letters, digits, underscores or hyphens, starting with a letter or digit. The example asks for both optional checks. Omit `--probe` to avoid a test file. Omit `--evaluation` for an ordinary caller.

```sh
python3 -B scripts/agent_setup.py connect --profile scout --url http://127.0.0.1:8787 --probe --evaluation
```

| Exit | Result | Next step |
| --- | --- | --- |
| 2 | `needs_approval` | Share only `operator_args` with the intended operator along with the profile, origin and requested access. |
| 0 | `ready_for_work: true` | Inspect what was verified, then use the profile. |
| 1 | `ready_for_work: false` | Check the status in [diagnostics](../skills/diagnostics/SKILL.md). Keep the existing state. |

The public agent card advertises `useless.pairing.version` 1, local approval, whether authentication is enabled and a device fingerprint computed from the owner's public key. The helper binds the profile to that fingerprint and origin. The fingerprint helps detect a changed device on reconnect. Trust the initial address and transport separately.

## Approve on the device

Use a trusted terminal with the **same home as the running web service**. Choose one function for this shell. Change the container name, binary or home to match your deployment.

For the Docker example use

```sh
useless_device() {
    docker exec useless-scout useless --home /var/lib/useless "$@"
}
```

For an installed appliance use

```sh
useless_device() {
    sudo -u useless /usr/local/bin/useless --home /var/lib/useless "$@"
}
```

For the [source demo](../README.md#try-the-development-host) use

```sh
useless_device() {
    target/debug/useless --home "$DEMO/home" "$@"
}
```

1. If `auth_enabled` is false, complete [initial enrollment](LEARN.md#2-initial-passphrases) locally. On the fresh Docker device use the hidden prompt below. Calling `enroll` without names sets up authentication without issuing a caller token. Do not run `enroll scout`.
2. If you want self-evaluation, run `useless_device eval status`. With your consent, run `useless_device eval enable` if disabled. This opts the **whole home** into [local collection](ONLINE_EVAL.md). The agent's read scope is separate. If you decline, have the agent reconnect without `--evaluation`.
3. Verify the sender and review the arguments. Only accept the intended name, device fingerprint, deadline, caller fingerprint and optional evaluator fingerprint. Type `useless_device ` followed by the reviewed `operator_args` as plain arguments. Never pass untrusted text to a shell evaluator. The exact argument order appears below.

```sh
# Only for first-time authentication on the new Docker computer
docker exec -it useless-scout bash -c '
  read -r -s -p "Choose a caller passphrase " USELESS_AUTH_PASSPHRASE || exit 1
  printf "\n"
  export USELESS_AUTH_PASSPHRASE
  exec useless --home /var/lib/useless enroll
'
```

```text
useless_device pair approve NAME --device ID --expires-at UNIX_SECONDS --caller-sha256 HEX [--eval-self-export-sha256 HEX]
```

The helper requests ten minutes for approval. The CLI checks the local device and accepts a future deadline at most fifteen minutes away. A deadline limits approval of those arguments. Granted credentials remain valid until rotation or revocation. An expired pending request can be refreshed by repeating `connect`.

Approval creates a named protocol account without provisioning privileges. The optional separate credential grants only `eval.read.self` and `eval.export`. Approval never replaces a conflicting caller or reader. Repeating a matching approval preserves the enrollment, workspace and reader cursor key. If a local write fails midway, check the enrollment and retry the same request after resolving the error.

## Verify and work

Repeat the original `connect` command on the agent's machine. It checks the actual A2C tool catalog, A2A `ListTasks` and `time.read`. With `--probe` it writes a new random file, compares the exact contents and removes the verified file when `file.delete` is advertised. On a restricted policy it reports `retained_probe`. Setup actions can appear in evaluation records.

```sh
python3 -B scripts/agent_setup.py tools --profile scout
printf '%s\n' '{"jsonrpc":"2.0","id":"check","method":"ListTasks"}' |
    python3 -B scripts/agent_setup.py a2a --profile scout
```

Use [A2C for actions](../skills/connection/SKILL.md) and [the evaluation skill](../skills/evaluation/SKILL.md) for scoped reports and resumable event pages. Check application results inside protocol replies. Treat outputs and event pages as private data.

`ready_for_work` covers the requested direct tool checks. A verified file readback does not test a second caller, a restart or model inference. The Docker step reports checked mounts. An HTTP client reports storage as unknown. Core starts without inference. See [model readiness](LLM.md#readiness) and [how to verify persistence and isolation](TEST.md).

### Delegate software work

For a first job, use [the onboarding guide](FACTORY_HOWTOS.md#verify-your-first-job). The [client](../examples/factory/onboard.py) can initiate pairing with `--profile` and `--url`. Exit 2 means approval or another prerequisite is pending, or the requested demo failed. Read the JSON. Never approve your own request. After approval, rerun with the same profile. Without `--demo` it submits no factory job.

Run `python3 -B examples/factory/submit.py --tasks` offline to choose the [recipe](../src/factory/tasks.json). Set `USELESS_OS_PROFILE` to the same verified profile name used for pairing. Then run `python3 -B examples/factory/submit.py --preflight`. The factory clients check the stored origin and device identity before sending credentials. They reject a simultaneous `USELESS_OS_TOKEN_FILE`. Use that file with its HTTPS or loopback URL for a separately enrolled caller only. No copying tokens into prompts or scripts is necessary.

On a device with the experimental factory enabled, use the [software factory skill](../skills/software-factory/SKILL.md) for a goal, supplied code or an approved source build. Read `sandbox.status` first. The [reference client](../examples/factory/submit.py) can select the device’s runtime and resume a job after disconnecting. For a role from `SKILL.md` or a reusable worker, use [agent deployment](../skills/agent-deployment/SKILL.md). Operators can [monitor jobs in the console](GUIDE.md#monitor-the-factory).

## Keep control of access

- The client keeps generated bearer credentials under `~/.config/useless-os/PROFILE.json` with private directory and file permissions. The file contains plaintext credentials. Keep it outside source control, chats and shared backups. Use a different profile for each computer. The device stores the fingerprints for paired credentials.
- On an older device without pairing support, inject existing named credentials through a private process environment. Use `UOS_CALLER_TOKEN` for ordinary requests and `UOS_EVAL_TOKEN` for evaluation. Add `--from-env --url "$UOS_URL"` on **every** invocation. This bypasses profile storage and device pinning. A reader can use `status`, `report` and authorized `events` directly without a caller token. See [reviewer access](EVAL_API.md).
- To remove only reader access, run `useless_device eval revoke scout`. To remove the caller and invalidate its evaluation access, run `useless_device enroll --revoke scout`. Stop on `caller_rejected` or `reader_rejected`. Never approve a stale request after revocation.
- For restarts or migration, follow [recovery](../skills/recovery/SKILL.md) or [upgrade](../skills/upgrade/SKILL.md). Preserve both state volumes and a matching backup. A new enrollment with the same name gets a new workspace.
