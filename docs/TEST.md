# Test Useless OS locally

This working tree is checked on the host with the stub driver. Ordinary-language jobs need the Docker image and the Qwen GGUF. The first documented job is a bench failure investigation. Dry-run the fixtures before any live model check. Live rows stay UNRUN until a named device run exists.

A cold-start map is in [Learn Useless OS](LEARN.md). The HOLD report is in [Release readiness](RELEASE_READINESS.md).

The machine underneath stays a normal Debian OS. User land handles the user's requests. The body does not parse language and does not give the user an interactive shell.

A cold-start map is in [Learn Useless OS](LEARN.md). Operator steps are in [How to use Useless OS](GUIDE.md).

## 1. Host checks

From the repository root:

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --no-fail-fast
python3 -m unittest discover -s tests -p 'test_bench*.py'
python3 -m unittest discover -s tests -p 'test_release_manifest.py'
python3 scripts/bench_eval.py --dry-run
python3 examples/bench/client.py --dry-run
python3 scripts/bench_soak.py --dry-run
cargo run --locked -- init
cargo run --locked -- boot
cargo run -- do skill.list
cargo run -- do dir.list
cargo run -- do time.read
cargo run -- do health.read
cargo run -- do disk.read
cargo run -- do net.status
cargo run -- do proc.list
cargo run -- do user.list
cargo run -- do net.conn
cargo run -- do svc.list
cargo run -- do sys.log
cargo run -- do flipper.list
cargo run -- do usb.list
cargo run -- do event.list
cargo run -- do pkg.search curl
cargo run -- do capacity.read
cargo run -- do memory.write person:ada --text "likes tea"
cargo run -- do script.run inline --text "echo hello-script"
cargo run -- intend "what can you do"
cargo run -- intend "what did I just ask"
```

Expected host results:

| Check | Result |
|---|---|
| `cargo test --locked --no-fail-fast` | 2026-12-23 PASS on this Mac. 83 unit, 101 runtime, 29 web |
| `cargo fmt --all -- --check` | 2026-12-23 PASS |
| `cargo clippy --locked --all-targets -- -D warnings` | 2026-12-23 PASS |
| `python3 scripts/bench_soak.py --dry-run` | Prints a UTC dry-run plan with 10080 slots. This is not a device soak |
| `python3 scripts/bench_eval.py --dry-run` | Checks 100 cases. Live model UNRUN |
| `python3 scripts/bench_eval.py --summary path/to/records.jsonl --planned examples/bench/cases.jsonl` | Offline summary. A dry run is never labeled live |
| `python3 examples/bench/client.py --dry-run` | Prints the planned A2C/A2A sequence. Live model UNRUN |
| `python3 -m unittest discover -s tests -p 'test_bench*.py'` | 2026-12-23 PASS. 35 tests |
| `python3 -m unittest discover -s tests -p 'test_release_manifest.py'` | 6 passed |
| Hosted CI | UNRUN |
| `skill.list` | 92 catalog lines |
| `do world.write place:desk --text "the small lamp"` | `remembered place:desk` |
| `do remind.list` | JSON reminder list |
| `do patrol.read` | JSON patrol snapshot |
| `do capacity.read` | JSON with `tier` and `notice` |
| `do memory.find tea` | JSON that names `person:ada` |
| `do script.run inline --text "echo hello-script"` | `hello-script` |
| `do code.write hello.py --text "print('hello-code')"` then `do code.run hello.py` | `hello-code` |
| `do code.write hello.js --text "console.log('hello-js')"` then `do code.run hello.js` | `hello-js` |
| Linux typed actions | JSON for time, health, disk, network, processes, users, connections, and services |
| `flipper.list` with no Flipper attached | `[]` or Bluetooth names only |
| `flipper.list` after `touch "$SMOKE/flipper.stub"` | USB and Bluetooth stub devices |
| Guest `flipper.list` | Denied |
| `usb.list` after a stub USB attach | JSON that names the stub device |
| Guest `usb.list` | Denied |
| `pkg.search curl` on macOS | `the package manager is not available on this machine` |
| `pkg.search 'curl;id'` | `package name is invalid` |
| `intend "..."` | `stub heard: ...`. The stub does not carry out the job. The resident owner keeps history in `mind/history.jsonl` |
| `do auth.status` on a fresh home | `caller authentication is off`. This cut has no factory passphrase |
| Public `web --listen 0.0.0.0:PORT` before `auth.enable` | `/api/hello` and the A2A card stay public. `/api/status` returns 401 |

Use a throwaway home when you do not want to touch `var/`:

```sh
SMOKE=$(mktemp -d /tmp/useless-smoke-XXXXXX)
cargo run -- --home "$SMOKE" --trusted trusted init
cargo run -- --home "$SMOKE" boot
cargo run -- --home "$SMOKE" do skill.read want-package
cargo run -- --home "$SMOKE" do file.write notes.txt --text hello
cargo run -- --home "$SMOKE" do file.read notes.txt
```

Host `intend`, `console`, and `web` start the resident owner and only echo. They do not prove the local mind. Stop the owner pid in that throwaway home when the check is done.

```sh
cargo run -- --home "$SMOKE" web
```

Then open `http://127.0.0.1:8787`. The page should open on Talk, with the bigger-LLM notice, a `>` prompt, and tabs for Desktop, Files, Features, Agents, and Device. On a wide window Talk stays visible beside the selected tool. Features lists which capacity features are on. Agents shows the A2A card and the `/a2a`, `/acp`, and `/a2c` doors. After authentication is on, issue a caller token from Agents and confirm the token is shown once. Click that caller name to revoke it. If `capacity.stub` forces a small machine, Features marks the limited names off and the page also shows the capacity notice. Send a line and confirm the stub reply. Use Desktop Browse to open `https://example.com` after that host is allowed. Use Camera after `touch "$SMOKE/camera.stub"` for a stub frame. `GET /api/features` and `GET /api/agents` return the same facts as JSON.

To prove web caller authentication, store a first passphrase, turn authentication on, reload the page, and enter that passphrase. There is no default value:

```sh
printf 'caller-pass\n' | cargo run -- --home "$SMOKE" do secret.ask auth
cargo run -- --home "$SMOKE" do auth.enable
```

The page should ask for the passphrase. A wrong passphrase stays on that form. The right passphrase opens the console.

With authentication still on, `GET /.well-known/agent-card.json` stays public. `POST /a2a` and `POST /a2c` return 401 until `/api/login`. After login, an A2C `HANDSHAKE` returns `HANDSHAKE_ACK` and no `shell`. After authentication is on, `do caller.add desk-agent` prints a caller token. The web Agents panel can issue the same kind of token and can revoke it. A caller token can list only its own A2A tasks. An unknown ACP `sessionId` is refused. `peer.login` stores a named caller token.

A listen address that is not localhost requires authentication even before `auth.enable`. `/api/hello` then reports `auth_required` true, and protected paths return 401 until the passphrase is stored and authentication is on.

To prove a live device notice, keep that page open and write a stub device:

```sh
printf 'usb Flipper Zero\n' > "$SMOKE/devices.stub"
```

Within a few seconds the transcript should show `There is a connected device: Flipper Zero. Do you want me to show them?`. The prompt stays usable. The body does not parse a yes or no answer.

The CLI console prints the same banner and notice:

```sh
cargo run -- --home "$SMOKE" console
```

## 2. Docker appliance checks

Download the GGUF, build the image, then run typed and ordinary-language checks. See [Docker](DOCKER.md) for the model hash.

```sh
docker build --platform linux/arm64 -f image/Dockerfile -t useless-os:cli .
docker run --rm --platform linux/arm64 --memory 8g useless-os:cli do skill.list
docker run --rm --platform linux/arm64 --memory 8g useless-os:cli do health.read
docker run --rm --platform linux/arm64 --memory 8g useless-os:cli do proc.list
docker run --rm --platform linux/arm64 --memory 8g useless-os:cli do user.list
docker run --rm --platform linux/arm64 --memory 8g useless-os:cli do net.status
docker run --rm --platform linux/arm64 --memory 8g useless-os:cli do pkg.search curl
docker run --rm --platform linux/arm64 --memory 8g useless-os:cli do pkg.search wget
docker run --rm --platform linux/arm64 --memory 8g useless-os:cli do pkg.install wget
docker run --rm --platform linux/arm64 --memory 8g useless-os:cli intend "I want wget"
docker run --rm -it --platform linux/arm64 --memory 8g useless-os:cli
```

Expected Docker results:

| Check | Result |
|---|---|
| `skill.list` | 92 catalog lines |
| `health.read` | Debian 13 facts |
| `proc.list` | Owner role, guests, and Debian processes |
| `user.list` | Debian user names |
| `pkg.search curl` | Trusted Debian source. `curl` is already installed in the image |
| `pkg.search wget` | Trusted preview with a `deb.debian.org` download URI |
| `pkg.install wget` | Installs wget from that URI |
| `intend "I want wget"` | The mind searches wget, shows the Debian source, and asks whether to install |
| Interactive console | Type ordinary language. `quit` or `exit` leaves |

Each `docker run --rm` starts with an empty home. Give the container at least 8 GB of memory. The first boot hashes the 2.5 GB model, so one-shot commands take about a minute before the action runs.

To keep device state across runs:

```sh
mkdir -p /tmp/useless-home
docker run --rm -it --platform linux/arm64 --memory 8g \
  -v /tmp/useless-home:/var/lib/useless \
  useless-os:cli
```

Then say `I want wget`, read the Debian source, and answer `yes` if you want the install.

## Soak monitor

`scripts/bench_soak.py` defaults to a local dry run. It uses UTC, accepts a fixture clock, and counts 10080 minute slots per week. It never reboots, unplugs, changes networking, or deletes data. A simulation never qualifies as a device run.

```sh
python3 -m unittest discover -s tests -p 'test_bench_soak.py'
python3 scripts/bench_soak.py --dry-run --clock 2026-12-23T00:00:00Z
```

A seven-day run on one designated device is UNRUN.

## 3. What host tests do not prove

- The stub is not Qwen. Host `intend` does not search packages or move folders.
- Host camera checks can use `camera.stub`. A live webcam needs the machine camera and `ffmpeg` or `fswebcam`.
- macOS has no `apt-get`. Package search and install are Docker checks.
- ISO boot is a separate check after `bash image/iso/build.sh`. See [Image](IMAGE.md).
- Raspberry Pi boot is a separate check after `bash image/pi/build.sh`.
- Live Wi-Fi list works with NetworkManager or macOS `networksetup`. A join needs a real network. Host checks can use `wifi.stub`.
- Live speech needs a speaker, a recorder, and a recognizer such as `whisper-cli` plus a GGML model. Host checks can use `speech.stub`.
- Live Qwen needs `llama-server`, the GGUF, and a signed `llama.cpp` trusted source. Host tests still use the stub.
- The rebuilt ARM64 ISO booted in QEMU on this Mac. Pi boot remains a separate check after `bash image/pi/build.sh`.
- A2A, ACP, and A2C host checks use the stub. A live ISO boot can serve the A2A card and A2C typed actions after the owner finishes the first model hash.
- Live SMTP, a real Wi-Fi join, and ISO and Pi boot are separate live checks. See [section 4](#4-live-smtp-real-wi-fi-join-and-iso-and-pi-boot).

## 4. Live SMTP, real Wi-Fi join, and ISO and Pi boot

These checks need a real mail host, a real wireless network, or a booted image. Host stubs do not prove them. Use a throwaway home. Do not paste a password or Wi-Fi passphrase into the chat.

### Live SMTP

Do not create `mail.stub`.

```sh
SMOKE=$(mktemp -d /tmp/useless-smtp-XXXXXX)
cargo run -- --home "$SMOKE" --trusted trusted init
cargo run -- --home "$SMOKE" boot
cargo run -- --home "$SMOKE" do mail.setup smtp.example.com --text "user@example.com from@example.com"
printf 'smtp-password\n' | cargo run -- --home "$SMOKE" do secret.ask smtp
cargo run -- --home "$SMOKE" do mail.status
cargo run -- --home "$SMOKE" do mail.send dest@example.com --text $'useless live smtp\nhello from this device'
```

Replace every example host, account, password, and recipient with a real mail service. `mail.setup` stores the SMTP host, user, and from address. If the host has no `://`, the body dials `smtps://`. Success is `sent internet mail to dest@example.com`. Confirm the letter in the recipient inbox. This live send has not been recorded yet.

### Real Wi-Fi join

Do not create `wifi.stub`.

```sh
SMOKE=$(mktemp -d /tmp/useless-wifi-XXXXXX)
cargo run -- --home "$SMOKE" --trusted trusted init
cargo run -- --home "$SMOKE" boot
cargo run -- --home "$SMOKE" do wifi.list
printf 'wifi-passphrase\n' | cargo run -- --home "$SMOKE" do secret.ask wifi
cargo run -- --home "$SMOKE" do wifi.join "RealSSID"
cargo run -- --home "$SMOKE" do net.status
```

Use a real SSID that this machine may join. macOS uses `networksetup`. Debian uses `nmcli`. Success is `joined RealSSID`. Then `net.status` should show that the machine has a route. A missing network is refused. Host list worked on this Mac on 23 Dec 2026. This Mac was not associated with Wi-Fi, so a real join was not run.

### ISO boot

Build first. See [Image](IMAGE.md).

```sh
USELESS_ARCH=arm64 bash image/iso/build.sh
```

On this Mac, boot the ARM64 ISO in QEMU with at least 8 GiB:

```sh
mkdir -p /tmp/useless-iso-boot
cp /opt/homebrew/share/qemu/edk2-aarch64-vars.fd /tmp/useless-iso-boot/vars.fd
qemu-system-aarch64 \
  -machine virt,accel=hvf,gic-version=3 \
  -cpu host \
  -m 8192 \
  -smp 4 \
  -drive if=pflash,format=raw,readonly=on,file=/opt/homebrew/share/qemu/edk2-aarch64-code.fd \
  -drive if=pflash,format=raw,file=/tmp/useless-iso-boot/vars.fd \
  -drive if=none,id=cd0,format=raw,readonly=on,file=image/cache/useless-os-arm64.iso \
  -device virtio-scsi-pci,id=scsi \
  -device scsi-cd,drive=cd0 \
  -netdev user,id=n1,hostfwd=tcp:127.0.0.1:18787-:8787 \
  -device virtio-net-pci,netdev=n1 \
  -device virtio-rng-pci \
  -nographic \
  -serial mon:stdio
```

The first boot hashes the local model. Wait up to 15 minutes. Then:

```sh
curl -sS http://127.0.0.1:18787/api/hello
curl -sS http://127.0.0.1:18787/.well-known/agent-card.json
```

The rebuilt ARM64 ISO already booted in QEMU on this Mac: kernel, systemd, web hello, A2A card, and A2C `time.read`. That boot used an earlier image. After this cut, ISO web requires caller authentication on protected paths. Hello and the A2A card stay public. Boot `image/cache/useless-os-arm64.img` the same way, with a virtio disk instead of the ISO CD. x86_64 ISO boot has not been recorded.

### Pi boot

```sh
bash image/pi/build.sh
```

Flash `image/cache/useless-os-pi-arm64.img` to a Pi 4 or Pi 5 SD card or USB disk. Power the board, wait for the owner, then open `http://<pi-address>:8787` and confirm `/api/hello`. Give an 8 GB Pi for the full feature rank. The Pi image on disk is older than this later cut. Pi boot has not been recorded.
