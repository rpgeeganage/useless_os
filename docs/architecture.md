# Architecture

Useless OS is an experimental agent-first appliance. The device exists to run one owning agent. The body is the runtime. The mind requests typed actions. Prompt, policy, skills, driver, and model enter only from a trusted location.

## Parts

```mermaid
flowchart TB
  subgraph Surfaces
    CLI["CLI console"]
    Web["Web console"]
    Intend["intend"]
    A2A["A2A"]
    ACP["ACP"]
    A2C["A2C"]
  end
  subgraph OwnerProc["Resident owner"]
    History["History"]
    Patrol["Patrol and device watch"]
    Mind["Local mind"]
  end
  subgraph Body["useless body"]
    Gate["Policy gate"]
    Cap["Capacity rank"]
    Actions["Typed actions"]
    Vault["Vault"]
    SQLite["SQLite memory"]
  end
  Debian["Debian OS"]
  Flipper["Flipper Zero companion"]

  CLI --> OwnerProc
  Web --> OwnerProc
  Intend --> OwnerProc
  A2A --> OwnerProc
  ACP --> OwnerProc
  A2C --> Gate
  Mind --> Gate
  Gate --> Cap
  Cap --> Actions
  Actions --> Vault
  Actions --> SQLite
  Actions --> Debian
  Actions --> Flipper
  Patrol --> Surfaces
```

| Part | Role in this cut |
|---|---|
| Owner key | Ed25519 key in `owner.key`. Signs the trusted bundle |
| Trusted source | Pinned directory with prompt, policy, skills, `llm.json`, model, and `bundle.sig` |
| Body | `useless`. Verifies the bundle, installs the vault, enforces policy and capacity, loads the driver, builds and kills guests |
| Driver | `stub` for host tests. `llama.cpp` for Docker, ISO, and Pi. `openai` is enhancement only |
| Mind | Resident owning agent. Console, web, `intend`, A2A, and ACP attach to that owner. A2C calls the typed body |
| Vault | Byte-for-byte copy of the last verified prompt, policy, skills, manifest, and model |
| Memory | SQLite database per owner and per guest. JSON world files remain a readable mirror |
| Capacity | Boot rank: survival, compact, or full. Later ranks stay off when the machine is short |
| Patrol | Disk, memory, model, guests, due reminders, and due calendar events |
| Guests | Named natural-language agents owned by the body |
| Flipper | Companion device. It does not run the owning mind |
| Machine | Host process, Debian 13 container, ARM64 or x86_64 ISO, or Raspberry Pi image |

## Boot order

```mermaid
sequenceDiagram
  participant Op as Operator
  participant Body as useless
  participant Trust as Trusted source
  participant Vault as Vault
  Op->>Body: boot
  Body->>Trust: load prompt, policy, skills, llm, model
  Body->>Body: verify hashes, driver, signature
  Body->>Vault: install verified bytes
  Body->>Body: mark booted
  Body->>Body: measure capacity
  Body->>Body: unlock vault if passphrase is available
  Body->>Body: write self-model
  Op->>Body: owner / console / web
```

1. Load the pinned owner public key.
2. Fetch prompt, policy, Agent Skills, LLM manifest, and model from the trusted source.
3. Verify hashes, driver allow list, and signature.
4. Install the vault.
5. Mark the device booted.
6. Measure RAM, CPU, and free disk. Write `mind/capacity.json`.
7. Unlock the vault when encryption is on and a passphrase is available.
8. Start the resident owner.
9. Accept mind actions through that owner.

If verification fails, boot stops and does not install the bad bundle.

## Action path

```mermaid
flowchart LR
  Req["do / mind tool"] --> Init{"initialized?"}
  Init -->|no| Deny1["not initialized"]
  Init -->|yes| Boot{"booted?"}
  Boot -->|no| Deny2["not booted"]
  Boot -->|yes| Pol{"in policy?"}
  Pol -->|no| Deny3["not allowed"]
  Pol -->|yes| Rank{"capacity allows?"}
  Rank -->|no| Deny4["limited on this machine"]
  Rank -->|yes| Handler["typed handler"]
  Handler --> Audit["audit line"]
  Audit --> Result["result"]
```

The mind never opens the owner key, never writes the vault, and never selects a driver. Network, package, script, and code work go through typed body actions. `script.run` starts `/bin/sh` in user land. `code.run` runs Python 3 or JavaScript in a user-land jail. The console still does not become a shell. External agents reach the mind over A2A or ACP, or the typed body over A2C. Those callers do not receive a shell or owner rights. A2A and ACP use the guest subset minus `script.run`. A2C can configure Wi-Fi and SMTP. Chat asks the body to capture those secrets. First boot has no factory caller passphrase. Localhost stays open until `secret.ask auth` and `auth.enable`. A public web listener requires authentication immediately. Each external agent can receive its own caller token.

## Capacity ranks

| Tier | Rule | What stays on |
|---|---|---|
| Survival | RAM under 2 GiB | Essential |
| Compact | RAM under 6 GiB, or fewer than 2 CPUs | Essential and good to have |
| Full | At least 6 GiB RAM and 2 CPUs | Every rank |

If free disk is under 256 MiB, backup, download, and speech stay off even on a full machine.

## LLM update path

```text
owner replaces trusted model or llm.json
   -> sign
   -> llm-update
   -> verify signature and model hash
   -> refuse if prompt, policy, or skills changed
   -> copy verified model into the vault
```

## Privilege split

The body is trusted for this experiment. The mind is not. The driver is a body component. The action API is the only intended path for mind effects.

A guest keeps a reduced policy. Guests may use files, world facts, SQLite memory, reminders, calendar, mail send and read, `script.run`, and jailed Python 3 or JavaScript. Guests cannot manage the device, secrets, SMTP setup, Wi-Fi, speech, vault encryption, caller authentication, peers, Flipper, packages, or other guests.

## Current limits

This cut runs as Debian userspace. It does not replace the kernel. See [Limits](LIMITS.md).

## Full behavior

[Learn Useless OS](LEARN.md) is the cold-start map. [How Useless OS works](HOW_IT_WORKS.md) is the complete description of this cut. [How to use Useless OS](GUIDE.md) is the operator path.
