# Test the claim you want to make

[Useless OS](../README.md) · [Docs](INDEX.md) · [Evaluation guide](EVALUATION.md) · [Recorded results](RELEASE_READINESS.md) · [Bench cases](../examples/bench/README.md) · [Limits](LIMITS.md)

**“The agent found the fault” is a bigger claim than “the request succeeded.”** For [run 27](../examples/bench/run-27.log), retrieve the report from the client's workspace. Check that it distinguishes the recovered camera from the disk fault. For [run 28](../examples/bench/missing-28.log), check that the agent leaves the missing cause unknown.

| Claim | Smallest useful check |
| --- | --- |
| The reference matches the inputs | [Compare the catalogs and manifests](#documentation-checks). |
| The runtime can store and retrieve a file | [Boot a disposable home](LEARN.md#1-what-this-os-is) and read a file after a second boot. |
| One caller cannot read another's report | Use two valid enrollments, check both can authenticate and verify that only the first can retrieve its report. |
| The model can investigate a failure | [Run a fresh case](#2-docker-appliance-checks) and inspect the file and its evidence. |
| The device survives a restart | Boot a persistent disk, check authentication and read a known file. |
| The device stays usable for a week | Optional later check. Collect timestamped samples on one named device. [The soak plan](#soak-monitor) defines the schedule. |

## 1. Host checks

Run from the repository root with the stable toolchain, rustfmt, Clippy and Python 3.12. These commands mirror [the Linux and macOS check workflow](../.github/workflows/check.yml). Record results for the exact revision and working tree in the [verification record](RELEASE_READINESS.md).

```sh
git rev-parse HEAD
git status --short
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --no-fail-fast
python3 -B -m unittest discover -s tests -p 'test_bench*.py'
python3 -B -m unittest discover -s tests -p 'test_release_manifest.py'
python3 -B -m unittest discover -s tests -p 'test_docs.py'
python3 -B -m unittest discover -s tests -p 'test_agent_setup.py'
python3 -B -m unittest discover -s tests -p 'test_openclaw_mcp.py'
python3 -B scripts/check_docs.py
python3 -B scripts/bench_soak.py --dry-run
python3 -B scripts/bench_eval.py --dry-run
python3 -B examples/bench/client.py --dry-run
```

### Check the software factory

Run `python3 -B -m unittest discover -s tests -p 'test_factory.py'` for task coverage, client routing, GitHub errors, redaction and incident redelivery. Use `cargo test --locked --example verify_factory --example verify_check` for both offline verifiers and `--verifier target/debug/examples/verify_factory` in the workflow test to check real paired evidence against a separately obtained public key. The [workflow smoke test](FACTORY_WORKFLOWS.md#try-the-refund-example) exercises real disposable sandboxes, A2C caller boundaries and local Git with scripted A2A and OTLP services. Use [runtime checks](OPENSHELL.md#verify-a-live-deployment) separately for retained builds and failure paths. The GitHub adapter uses simulated API responses in the Rust suite.

Run the [cross-runtime suite and record results](VALIDATION.md#run-the-suite) on a prepared test device. A local Docker pass provides no evidence of a guest boot, gateway policy or physical board.

Run the [private verification fixture](PR_VERIFICATION.md#automated-coverage) with the Python and Rust suites. Keep the live engine drill separate.

Use the [factory how-tos](FACTORY_HOWTOS.md) to reproduce offline builder and isolation checks, the local model trial and an optional local collector run. The workflow test also stops its own CLI during verification, checks recovery and verifies selective retry after a transient telemetry failure. For the optional local model trial, add `--role` to also register a reviewer and send one A2A task. This uses a larger context for the skill catalog. The live GitHub command is separate and can create public history. Keep it out of automatic tests.

### Check the web console

The [browser test](../tests/console.cjs) opens a disposable loopback device with the stub driver. It checks all seven views at five widths, reads a sample file, checks a missing report and simulates a provider key failure. Synthetic jobs exercise dashboard links, feature flags, runtime selection, verification, telemetry, filtering, pause and cleanup. Reproduce the [factory runtime checks](OPENSHELL.md#verify-a-live-deployment) separately. It uses synthetic credentials and intercepts provider writes. Linux CI runs it with Node and Chrome. For a local run set `CHROME_BIN` to your Chrome executable.

```sh
cargo build --locked
npm install --prefix target/console-tools --no-audit --ignore-scripts --no-package-lock playwright-core@1.66.1
NODE_PATH="$PWD/target/console-tools/node_modules" CHROME_BIN="$(command -v google-chrome)" node tests/console.cjs
```

Inspect `target/console-checks/` for layout regressions. The stub cannot establish model quality. The OpenClaw unit tests cover the bridge locally. A live Gateway needs its [own check](OPENCLAW.md).

### Narrow down a failing test

Choose one test at a time. Confirm the runner reports a matching test. The [runtime suite](../tests/runtime.rs) checks local behavior and the [web suite](../tests/web.rs) exercises protocols and recovery.

```sh
cargo test --locked --test runtime t20_model_high_impact_actions_need_approval
cargo test --locked --test runtime t24_owner_uses_a_private_unix_socket
cargo test --locked --test runtime t40_bench_profile_allowlist_is_exact
cargo test --locked --test runtime p3_core_boots_without_weights_and_direct_disk_read_works
cargo test --locked --test runtime p6_local_enroll_issues_callers_without_bench_policy_change
cargo test --locked --test runtime p1_a2a_missing_file_is_unverified_and_blocks_successor
cargo test --locked --test web t05_named_tokens_reach_protocol_routes_only
cargo test --locked --test web external_agent_pairs_checks_its_workspace_and_observes_revocation
cargo test --locked --test web t34_task_is_persisted_before_the_turn
cargo test --locked --test web t35_duplicate_a2c_runs_once
cargo test --locked --test web t52_private_bind_and_restart_keep_state
```

### Try the operator path

Start with the [private development home](LEARN.md#1-what-this-os-is). Keep the same terminal and `DEMO` variable. Use a fresh file name if you repeat the check.

```sh
target/debug/useless --home "$DEMO/home" do skill.read read-file
target/debug/useless --home "$DEMO/home" do file.write smoke.txt --text "camera restored"
target/debug/useless --home "$DEMO/home" boot
target/debug/useless --home "$DEMO/home" do file.read smoke.txt
target/debug/useless --home "$DEMO/home" do capacity.read
target/debug/useless --home "$DEMO/home" do boot.recovery
```

Expect the exact note after boot. Check the capacity and recovery records for limitations. Try [the job preview](CLI.md#agent-jobs) and confirm the proposed report stays unwritten. Use [the action catalog](CLI.md#action-output) for expected results on other devices.

### Try the browser and protocol paths

1. [Enroll and start the listener](LEARN.md#2-initial-passphrases). Open the browser. A wrong passphrase should leave you at login. A correct passphrase should open **Talk**. The stub echoes a prompt.
2. Compare **Features** and **Agents** with the operator's `/api/features` and `/api/agents` responses. Check the capacity notice when features are limited.
3. In a session without credentials, verify that hello and the agent card load. Protected requests should return 401. If a reverse proxy terminates TLS in front of the loopback listener, repeat that unauthenticated refusal through HTTPS.
4. [Make a named A2C request](LEARN.md#6-call-the-device-as-an-external-agent). Expect `HANDSHAKE_ACK` and access to `time.read`. An authenticated named token should receive 403 on the operator's `/api/status`.
5. Check that a caller sees only its own A2A tasks and that an unknown ACP session is refused. Revoke the test enrollment and confirm its token stops working.

For a simulated device notice only, use another shell with the same disposable home path. Leave the browser open while adding the fixture.

```sh
printf 'usb Flipper Zero\n' > "$DEMO/home/devices.stub"
```

Check for a device notice and a usable prompt. Record this as a fixture test. [Stop the demo](GUIDE.md#11-stop-and-reset) before moving to a new home.

## Documentation checks

Run the documentation checker from the repository root after changing a profile, model, skill or public page. It compares catalogs, resolves local links and checks fenced JSON and shell syntax without executing operator examples.

```sh
python3 -B scripts/check_docs.py
python3 -B -m unittest discover -s tests -p 'test_docs.py' -v
```

When a name changes, check its arguments and example against the handler too. This comparison checks names and manifest values only. Keep the full action list in [CLI](CLI.md#do), the bench list in [Policy](POLICY.md#bench-and-development), model settings in [LLM](LLM.md#manifest) and dated results in [the verification record](RELEASE_READINESS.md).

## 2. Docker appliance checks

Use [the development web container](DOCKER.md#storage-and-cold-start) and its paired volumes. Complete [local enrollment](DOCKER.md#private-bind-authentication-and-recovery). Record the image ID, profile, architecture, available RAM, model hash and cold-start time.

```sh
docker exec useless-web useless --home /var/lib/useless do health.read
docker exec useless-web useless --home /var/lib/useless do capacity.read
docker exec useless-web useless --home /var/lib/useless llm-status
docker exec useless-web cat /var/lib/useless/mind/model.state
```

On Core, start by checking that direct actions work before connecting a provider. For reasoning, wait for `Ready` and try a small ordinary-language task. A development-only package search can show a source preview. Treat install permission and [local approval](CLI.md#package-decisions) as separate checks.

### Collect a real report

For the exact setup and commands, follow [one live case](EVALUATION.md#2-prepare-a-disposable-device) or [compare full runs](EVALUATION.md#4-run-the-suite). The checks below also apply when using your own client.

1. Use an empty workspace and the [live reference client](../examples/bench/README.md#live-reference-client) with two new credentials. Record the actual profile. On bench, [enroll both callers locally](DOCKER.md#enroll-bench-callers).
2. Confirm the first credential staged the right log. Inspect [the A2A job scores](HOW_IT_WORKS.md#check-the-report) and retrieve the file through A2C. Keep the input, actual output, task ID and elapsed time together. Exclude tokens and passphrases.
3. Verify the second enrollment is valid and cannot read the report. Check the report against the log by hand. Repeat with the missing-evidence case in another clean workspace.
4. Restart the same container. Verify the previous enrollment still works, a revoked token fails and the first report is unchanged.

[The 100-case evaluator](../scripts/bench_eval.py) can check fixtures, summarize records, and run the scored live cases against a loopback device. Use a disposable development home with a configured provider. Choose a new records path. `--enroll` creates fresh callers for each scored case. Existing credentials may run one `--case` only on an empty workspace. The runner refuses a nonempty workspace, an existing records file and an existing scoring directory, and it leaves those files unchanged. Inspect each recorded task ID and state. A completed transport reply is not enough: the envelope needs JSON-RPC `2.0`, denial cases need a JSON reply with `outcome` `denied` and the matching `action`; duplicate keys or free-text refusals are not a pass, and a development home is not a signed bench-policy proof. After a failed or interrupted case, inspect the records written so far and the matching scoring directory. Confirm the staged inputs are still present and unchanged. The runtime `cwd` file is bookkeeping and is not an extra path. Handover and follow-up answers may keep an `open:` prefix. Report cases accept colon labels or a heading with the value on the next line. The unresolved-cause field must contain and affirm the fixture cause phrase. An affirmed phrase still passes with a later contrast. Missing-evidence and incomplete-files reports must keep the cause unknown and must not name a fixture cause, recovered-issue phrase, or listed alias the staged log does not fully record. An incomplete-files report may quote the truncated log line. A recovered-issue value of none cannot also name a recovered fault. Time-ordered event lists still need the expected order. A modified or removed protected input is recorded as data loss. Score the report only from the primary caller's successful A2C read. Record isolation as `verified`, `leak`, `inconclusive` or `skipped`. A supplied `intervention: true` is `observed` and cannot qualify for a live pass. The scored set is 80 non-reserved A2A and ACP cases. Reserved cases are recorded as excluded. A runner that has not produced attributable per-case records does not complete live evaluation. `--summary --live` is only a label until the records show a complete plan, consistent identity and device evidence.

## Soak monitor

```sh
python3 -B -m unittest discover -s tests -p 'test_bench_soak.py'
python3 -B scripts/bench_soak.py --dry-run --clock 2026-12-23T00:00:00Z
```

[The soak script](../scripts/bench_soak.py) plans 10,080 UTC minute slots over seven days. A fixture clock makes the plan repeatable. `--live` prints a plan and exits with status 2. For an actual device trial, retain observed samples, gaps, restarts, planned maintenance and interventions. Keep the revision, device ID and start and end times with the record.

## 3. What host tests do not prove

- A stub reply cannot establish Qwen's ability to select an action or interpret a log.
- A camera frame from `camera.stub`, a simulated USB event or a speech fixture cannot establish physical device support. Test a real camera, speaker, microphone and recognizer separately.
- A mocked mail sink cannot establish inbox delivery. Listing networks cannot establish a successful join.
- A running container cannot establish EFI boot, persistent VM storage or Pi operation. Test each target independently.

See [fixture paths](STATE.md#test-fixtures) and [live checks](#4-live-smtp-real-wi-fi-join-and-iso-and-pi-boot).

## 4. Live SMTP, real Wi-Fi join, and ISO and Pi boot

Use a separate [development home](LEARN.md#1-what-this-os-is) without stub marker files for each host test. Live checks can send mail or change the active network. Use only your own test accounts and authorized devices. Keep secrets in the hidden prompt.

### Live SMTP

Replace the example host, account, sender and recipient with values for a test mailbox you control. Review the destination before sending.

```sh
target/debug/useless --home "$DEMO/home" do mail.setup smtp.example.com \
  --text "user@example.com from@example.com"
target/debug/useless --home "$DEMO/home" do secret.ask smtp
target/debug/useless --home "$DEMO/home" do mail.status
target/debug/useless --home "$DEMO/home" do mail.send dest@example.com \
  --text "Useless OS delivery test
Check the disk before run 29."
```

A host without a scheme selects `smtps://`. Check the recipient's inbox for the subject and body before recording a successful delivery.

### Real Wi-Fi join

Use a local console so a network change cannot lock you out. The host needs macOS `networksetup` or Debian's `nmcli` and a visible wireless interface. Replace `TestSSID` with the authorized test network.

```sh
target/debug/useless --home "$DEMO/home" do wifi.list
target/debug/useless --home "$DEMO/home" do secret.ask wifi
target/debug/useless --home "$DEMO/home" do wifi.join "TestSSID"
target/debug/useless --home "$DEMO/home" do wifi.status
target/debug/useless --home "$DEMO/home" do net.status
```

Check the actual association and route. Keep scan, join and connectivity results separate.

### ISO boot

[Build the image](IMAGE.md#3-build-the-bootable-iso-and-vm-disk) first. The command below uses the Local filename. For Core, substitute `image/cache/useless-os-core-arm64.iso`. This example uses Apple silicon, HVF, 8 GiB RAM and Homebrew's QEMU paths. Confirm both firmware files exist and host port 18787 is free. Use a fresh variables file per device.

```sh
EFI=$(mktemp -d)
cp /opt/homebrew/share/qemu/edk2-aarch64-vars.fd "$EFI/vars.fd"
qemu-system-aarch64 \
  -machine virt,accel=hvf,gic-version=3 \
  -cpu host \
  -m 8192 \
  -smp 4 \
  -drive if=pflash,format=raw,readonly=on,file=/opt/homebrew/share/qemu/edk2-aarch64-code.fd \
  -drive if=pflash,format=raw,file="$EFI/vars.fd" \
  -drive if=none,id=cd0,format=raw,readonly=on,file=image/cache/useless-os-arm64.iso \
  -device virtio-scsi-pci,id=scsi \
  -device scsi-cd,drive=cd0 \
  -netdev user,id=n1,hostfwd=tcp:127.0.0.1:18787-:8787 \
  -device virtio-net-pci,netdev=n1 \
  -device virtio-rng-pci \
  -display none \
  -serial mon:stdio
```

From another terminal, after the services start, check public discovery and a protected route.

```sh
curl -fsS http://127.0.0.1:18787/api/hello
curl -fsS http://127.0.0.1:18787/.well-known/agent-card.json
curl -sS -o /dev/null -w '%{http_code}\n' http://127.0.0.1:18787/api/status
```

Expect 401 for the last request on the appliance. The serial boot log is separate from the tty1 console. On the serial console, set a local `operator` password on first connection, log in as `operator`, then enroll callers from that shell. The operator password is not a caller passphrase. Record authenticated access only after completing that local enrollment. The headless command above checks boot and HTTP access. GRUB edits and `init=/bin/bash` are interventions.

For persistence, use a working copy of the raw VM disk. Replace the three CD and SCSI options with `-drive if=virtio,format=raw,file=PATH_TO_COPY`. Write a test file, shut the guest down cleanly and check that file and authentication after restart. Record an x86-64 boot separately on matching hardware or a suitable VM.

### Pi boot

Physical Pi boot is a later stage. Use [the Pi build](IMAGE.md#4-build-the-raspberry-pi-image). Confirm the target is a spare SD card before writing it. Flashing replaces its contents. On an isolated network, check local boot, `/api/hello`, unauthenticated refusal and local enrollment. Record the model state, available disk space and a retrieved report after restart. If a step is blocked, record the last successful step.
