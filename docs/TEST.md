# Test Useless OS locally

This cut is tested on the host and as a Debian 13 ARM64 Docker image. Host tests use the stub driver. Ordinary-language jobs need the Docker image and the Qwen GGUF.

The machine underneath stays a normal Debian OS. User land handles the user's requests. The body does not parse language and does not give the user an interactive shell.

Operator steps are in [How to use Useless OS](GUIDE.md).

## 1. Host checks

From the repository root:

```sh
cargo test
cargo run -- init
cargo run -- boot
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
| `cargo test` | 19 unit tests, 50 runtime integration tests, and 2 web console tests pass |
| `skill.list` | 91 catalog lines |
| `do world.write place:desk --text "the small lamp"` | `remembered place:desk` |
| `do remind.list` | JSON reminder list |
| `do patrol.read` | JSON patrol snapshot |
| `do capacity.read` | JSON with `tier` and `notice` |
| `do memory.find tea` | JSON that names `person:ada` |
| `do script.run inline --text "echo hello-script"` | `hello-script` |
| Linux typed actions | JSON for time, health, disk, network, processes, users, connections, and services |
| `flipper.list` with no Flipper attached | `[]` or Bluetooth names only |
| `flipper.list` after `touch "$SMOKE/flipper.stub"` | USB and Bluetooth stub devices |
| Guest `flipper.list` | Denied |
| `usb.list` after a stub USB attach | JSON that names the stub device |
| Guest `usb.list` | Denied |
| `pkg.search curl` on macOS | `the package manager is not available on this machine` |
| `pkg.search 'curl;id'` | `package name is invalid` |
| `intend "..."` | `stub heard: ...`. The stub does not carry out the job. The resident owner keeps history in `mind/history.jsonl` |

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

Then open `http://127.0.0.1:8787`. The page should show the ASCII banner, the bigger-LLM notice, the Codex-style terminal, the desktop viewer, and a `>` prompt. If `capacity.stub` forces a small machine, the page also shows the capacity notice. Send a line and confirm the stub reply. Use Browse to open `https://example.com` after that host is allowed. Use Camera after `touch "$SMOKE/camera.stub"` for a stub frame.

To prove web caller authentication, store a passphrase, turn authentication on, reload the page, and enter that passphrase:

```sh
printf 'caller-pass\n' | cargo run -- --home "$SMOKE" do secret.ask auth
cargo run -- --home "$SMOKE" do auth.enable
```

The page should ask for the passphrase. A wrong passphrase stays on that form. The right passphrase opens the console.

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
| `skill.list` | 91 catalog lines |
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

## 3. What host tests do not prove

- The stub is not Qwen. Host `intend` does not search packages or move folders.
- Host camera checks can use `camera.stub`. A live webcam needs the machine camera and `ffmpeg` or `fswebcam`.
- macOS has no `apt-get`. Package search and install are Docker checks.
- ISO boot is a separate check after `bash image/iso/build.sh`. See [Image](IMAGE.md).
- Raspberry Pi boot is a separate check after `bash image/pi/build.sh`.
- Live Wi-Fi join needs NetworkManager. The Pi image installs it. The Docker image and the ISO do not. Host checks can use `wifi.stub`.
- Live speech needs a speaker, a recorder, and optionally a recognizer. Host checks can use `speech.stub`.
- This cut's Docker image was not rebuilt on the last documentation pass.
