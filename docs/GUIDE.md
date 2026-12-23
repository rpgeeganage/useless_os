# How to use Useless OS

This is the operator guide for the current cut. The body does not parse your language. You talk to the owning mind. The mind asks the body for typed actions.

A cold-start map, including the first passphrase, is in [Learn Useless OS](LEARN.md). The full documentation set is in [Documentation](INDEX.md). If a behavior is not in [How Useless OS works](HOW_IT_WORKS.md), this cut does not implement it.

## 1. Choose a machine

```mermaid
flowchart TD
  Start["Where will it run?"] --> Host["This Mac or Linux host"]
  Start --> Docker["Docker on ARM64"]
  Start --> ISO["ARM64 or x86_64 ISO"]
  Start --> Pi["Raspberry Pi image"]
  Host --> Stub["Stub mind. Use do for typed jobs"]
  Docker --> Qwen["Local Qwen mind"]
  ISO --> Qwen
  Pi --> Qwen
```

| Place | Mind | What it proves |
|---|---|---|
| Host `cargo run` | `stub` | Body, policy, skills, typed actions |
| Docker image | `llama.cpp` + Qwen3 4B | Ordinary-language jobs |
| ISO or Pi image | Same as Docker | Booted appliance. The ARM64 ISO booted in QEMU on this Mac. Pi boot is still a separate check |

Give Docker at least 8 GiB of memory for the full rank. See [capacity](#7-read-the-capacity-notice).

## 2. Start on the host

From the repository root:

```sh
cargo run -- init
cargo run -- boot
cargo run -- console
```

`boot` prints `booted <hash>`. If features are limited, it also prints the capacity notice.

The console prints the banner, says whether a bigger LLM is connected, names limited features, and asks about any device that is already attached. Type ordinary language. `quit` or `exit` closes the console.

One-shot prompt:

```sh
cargo run -- intend "what can you do"
```

On the host stub, `intend` replies `stub heard: ...`. That proves the owner loop. It does not prove Qwen.

Typed action, useful on the host:

```sh
cargo run -- do skill.list
cargo run -- do file.write notes.txt --text hello
cargo run -- do file.read notes.txt
```

Web console:

```sh
cargo run -- web
```

Open `http://127.0.0.1:8787`. The page opens on Talk. First boot has no factory passphrase. Localhost stays open until you turn caller authentication on. A public listen address asks for the passphrase immediately. Use Features to see which jobs this machine can run. Use Agents to see the channel another agent should call. After authentication is on, type a caller name on Agents and issue a token. The token is shown once. Click that caller name to revoke it.

## 3. Start the Docker appliance

Download the GGUF, build, and run. Full commands are in [Docker](DOCKER.md).

```sh
docker run --rm -it --platform linux/arm64 --memory 8g useless-os:cli
```

The entrypoint initializes on first start, boots, starts the owner, and opens the console.

Web console:

```sh
docker run --rm --platform linux/arm64 --memory 8g -p 8787:8787 useless-os:cli web
```

Then open `http://127.0.0.1:8787`. The image listens on `0.0.0.0:8787`, so the page requires the first caller passphrase. Unlock a running web container with `docker exec`, `secret.ask auth`, and `auth.enable`. See [Docker](DOCKER.md) and [Initial passphrases](LEARN.md#2-initial-passphrases).

## 4. Talk to the mind

Say what you want. Examples:

- `goto my home folder`
- `list the files`
- `remember that Ada likes tea`
- `run a script that prints the date`
- `build an agent that keeps notes`
- `I want wget`

The mind may load a skill, then request a body action. If no skill covers a real job, it can write a workspace script and ask for `script.run`. If the catalog cannot do the job, it can record a gap.

The body never treats your sentence as a command. Language is not authority. Policy is.

## 5. Files, desktop, and packages

Home is the workspace. File paths stay inside it.

Everyday jobs: read, write, copy, move, find, pack, unpack, download, browse a page, camera, screenshot, sound, clipboard, removable disk.

A package request searches the Debian archive, shows the trusted download source, and installs only after you agree. On macOS, `pkg.search` reports that the package manager is not available. Use Docker for package checks.

## 6. Memory, calendar, mail, and scripts

These are typed actions. On Docker, ask in ordinary language. On the host, use `do`.

Remember something:

```sh
cargo run -- do memory.write person:ada --text "likes tea"
cargo run -- do memory.find tea
```

World facts still work and stay mirrored in JSON:

```sh
cargo run -- do world.write place:desk --text "the small lamp"
```

Calendar and local mail:

```sh
cargo run -- do calendar.add meet --text "1h talk to ada"
cargo run -- do mail.send owner --text "hello"
```

Local mail stays on this device. A recipient with `@` is internet mail. Ask in ordinary language to set SMTP, or call `mail.setup`, then let the body capture the password with `secret.ask smtp`. Another agent uses A2C `mail.setup` and `secret.store`.

Run a user-land script:

```sh
cargo run -- do script.run inline --text "echo hello-script"
```

A named script must live in the workspace. The console still does not become a shell.

If no skill covers a job, write Python 3 or JavaScript in the workspace:

```sh
cargo run -- do code.write hello.py --text "print('hello-code')"
cargo run -- do code.run hello.py
```

That path accepts only `.py` and `.js`. The program cannot change the system.

## 7. Read the capacity notice

Boot measures RAM, CPU count, and free disk.

```mermaid
flowchart TD
  Measure["Measure RAM, CPU, disk"] --> Survival{"RAM under 2 GiB?"}
  Survival -->|yes| Ess["Essential only"]
  Survival -->|no| Compact{"RAM under 6 GiB or fewer than 2 CPUs?"}
  Compact -->|yes| Good["Essential + good to have"]
  Compact -->|no| Full["All ranks"]
  Disk{"Free disk under 256 MiB?"} --> DiskOff["Backup, download, and speech stay off"]
```

| Rank | Stays on when | Features |
|---|---|---|
| Essential | Always | Files, skills, health, disk, network facts, world memory, SQLite memory, reminders, patrol, packages, capacity notice |
| Good to have | At least 2 GiB RAM | Browse, download, camera, screenshot, sound, clipboard, removable disks, backup, guests, calendar, mail, Wi-Fi, scripts, Python 3 and JavaScript |
| Nice to have | At least 6 GiB RAM and 2 CPUs | Speech, vault encryption, peer devices, frontier enhancement |

Caller authentication stays available on every rank.

If a rank is off, the console says:

```text
I am limiting these features, since this machine does not have enough capacity: ...
```

Ask the body:

```sh
cargo run -- do capacity.read
```

Host tests stay on the full rank unless `capacity.stub` forces a smaller machine.

## 8. Later world jobs

These need the nice-to-have or good-to-have rank, and the matching host tool.

| Job | Needs | Host stub |
|---|---|---|
| Wi-Fi list and join | `nmcli`, macOS `networksetup`, or `wifi.stub` | Write network names into `wifi.stub` |
| Speak | `say`, `espeak-ng`, or `espeak`, or `speech.stub` | Write heard text into `speech.stub` |
| Listen | `ffmpeg`, optional `whisper-cli`, or `speech.stub` | Same stub file |
| Internet mail | Chat `mail.setup` then `secret.ask smtp`, or A2C `mail.setup` then `secret.store smtp` | Write `mail.stub` to keep the letter on the device |
| Vault encryption | Passphrase in `USELESS_VAULT_PASSPHRASE` or `secret.ask` vault | Host check can enable, lock, and unlock |
| Caller authentication | First store a passphrase with `secret.ask auth` or `USELESS_AUTH_PASSPHRASE`, then `auth.enable` | CLI console and web page ask for the passphrase. There is no factory default. A public listen requires this immediately |
| Caller token | `caller.add NAME`, or issue one on the web Agents panel, after authentication is on | One external agent gets its own token |
| Peer devices | Another Useless OS web address, `peer.scan`, or `peer.stub` | `peer.login` stores a named caller token. `peer.status` and `peer.tell` talk to that device. `peer.tell` uses A2A |

On localhost this cut ships with caller authentication off. `auth.status` prints `caller authentication is off` until you enable it. A public listen asks for the passphrase immediately, even before `auth.enable`. When authentication is on, the CLI console and the web page both ask for the caller passphrase before the mind answers. Do not paste that passphrase into the chat.

Store the first caller passphrase:

```sh
printf 'choose-a-passphrase\n' | cargo run -- do secret.ask auth
cargo run -- do auth.enable
cargo run -- do auth.status
```

The complete first-boot secret path is in [Learn Useless OS](LEARN.md#2-initial-passphrases).

A live SMTP send, a real Wi-Fi join, and ISO and Pi boot are separate checks. Host stubs do not prove them. Follow [Test](TEST.md#4-live-smtp-real-wi-fi-join-and-iso-and-pi-boot).

## 9. Build a guest agent

Say `build an agent that keeps notes`, or:

```sh
cargo run -- do guest.build helper --text "keep notes"
cargo run -- do guest.tell helper --text "write the shopping list"
cargo run -- do guest.kill helper
```

A guest has a name, a job, a folder, reduced policy, SQLite memory, and history. A guest can use jailed Python 3 or JavaScript and can send mail. A guest cannot build other agents, store secrets, set SMTP, install packages, or control Wi-Fi, speech, the vault, caller authentication, or peers.

## 10. Frontier enhancement

The local mind stays in charge. To store a frontier key, ask the mind to set up Claude, or:

```sh
cargo run -- do secret.ask frontier
```

The body captures the key. The mind never receives it. `mind.enhance` works only after the key is stored, and only on a full-capacity machine.

## 11. Stop and reset

There is no reset command. Stop leftover guests, delete the home directory, and run `init` again.

On the host, stop a leftover owner with the pid in `var/owner.pid` if a throwaway check left one running.

## Next

- Cold start and first passphrase: [Learn Useless OS](LEARN.md)
- Command list: [CLI](CLI.md)
- Skill catalog: [Skills](SKILLS.md)
- Exact behavior: [How Useless OS works](HOW_IT_WORKS.md)
- Local checks: [Test](TEST.md)
- Images: [Image](IMAGE.md)
