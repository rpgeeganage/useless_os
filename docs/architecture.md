# Architecture

[Useless OS](../README.md) · [Docs](INDEX.md) · [Request walkthrough](HOW_IT_WORKS.md) · [Boot recovery](TRUSTED_SOURCE.md)

**One resident agent can serve many clients.** The request carries its origin and identity all the way to the action handler. Those details decide which files a client sees and which actions it may request.

For factory work, [isolation and runtime routing](ISOLATION.md) describes the path from a caller requirement to a managed sandbox. The [validation tracker](VALIDATION.md) records what has run on real systems.

## Parts

```mermaid
flowchart TB
  subgraph Clients
    UI["Console · web · intend"]
    RPC["A2A tasks · ACP sessions"]
    Direct["Local do · A2C tools"]
  end
  UI --> Owner
  RPC --> Owner
  subgraph Owner["Resident owner"]
    History["Scoped history"] --> Model["Core · Local · Remote · Stub"]
    Model --> Request["Proposed action"]
  end
  Request --> Gate
  Direct --> Gate
  subgraph Runtime["useless runtime"]
    Gate{"Policy · actor · origin · capacity"} --> Handler["Typed handler"]
    Handler --> Workspace["Actor workspace"]
    Handler --> Records["Audit · receipts · observations"]
    Vault["Verified inputs"] --> Gate
  end
  Handler --> Host["Host or Debian appliance"]
  style Gate fill:#1b1411,color:#85f99e,stroke:#85f99e
  style Model fill:#ffe5bf,color:#1b1411,stroke:#f96e1b
```

The operator's web listener and the owner process have different jobs. The web listener accepts HTTP. The owner uses a private Unix socket, normally `o.sock` in its home. A long home path can move the socket into the temporary directory. `owner.port` contains the marker `unix`. A resident `llama-server` uses a separate loopback TCP endpoint.

## Boot order

```mermaid
flowchart LR
  A["Pinned inputs"] --> B{"Verified and compatible?"}
  B -->|Yes| C["Stage and install"]
  B -->|Eligible failure| D{"Saved signed generation?"}
  D -->|Yes| E["Recover"]
  D -->|No| F["Stop"]
  B -->|Incompatible data| F
  C --> G["Booted"]
  E --> G
  G --> H["Start owner"]
```

1. The operator [makes a private copy](LEARN.md#1-what-this-os-is) of the trusted inputs for each home. `init` creates the device keys, writes `bundle.sig` **in the supplied directory** and pins that path in `config.json`. Reusing a writable directory across homes can replace the first device's signature.
2. `boot` checks state compatibility, validates the staged bundle and checks the selected driver. [Recovery](TRUSTED_SOURCE.md#recovery) can select a verified saved generation.
3. The runtime backs up the existing vault, installs the chosen bytes and records the generation on a normal boot. Boot invalidates pending package approval, clears pending secret exchange and rotates the observation journal.
4. It measures capacity, attempts memory unlock and requests a self-model. Boot success establishes an installed bundle. Check [model readiness](LLM.md#readiness) separately.
5. `owner` starts the socket and manages the selected inference mode. Core can serve direct actions without starting a model. A client can start the owner on demand. The service restores eligible guests and starts device monitoring and patrol.

## Action path

[Request context](../src/context.rs) identifies the actor, origin and request. [Effective rights](../src/rights.rs) combine signed policy, channel limits and available features. The [gate](../src/gate.rs) checks that context again and enforces origin-specific restrictions before dispatch. Handler checks cover details such as paths and hosts.

For example, an A2C client can stage `run-27.log` and use A2A to request a new report. The same named account reaches the same workspace. Its A2A conversation remains scoped separately. Inspect [state](STATE.md) for the file layout.

## Capacity ranks

| Tier | Selection | Eligible ranks |
| --- | --- | --- |
| Survival | Under 2 GiB RAM | Essential |
| Compact | Otherwise, under 6 GiB RAM or fewer than 2 CPUs | Essential and good to have |
| Full | At least 6 GiB RAM and 2 CPUs, below any large threshold | Essential, good and nice |
| Large | At least 8 GiB RAM, 4 CPUs and 2 GiB free | Also eligible for parallel jobs and Kata |

The [feature flags and scheduler](FEATURES.md) apply additional rules to managed work across all tiers. Available CPUs, visible cgroup quotas, RAM, storage and `features.json` determine the limit on each device. Under 256 MiB of free disk, backup, download, speech and new managed jobs are limited even in the full tier. The [capacity catalog](../src/capacity.rs) groups features. Actual use still requires permission, host tools and hardware. The 8 GiB Docker example gives the model additional room.

## LLM update path

Use [provider configuration](LLM.md#configure-remote) for a remote endpoint or model name. Use `sign` followed by `llm-update` to replace a signed model pack. Changes to the prompt, skills or policy need a full boot. Check the installed hashes, then check the running model. See [driver updates](LLM.md#update-path).

## Privilege split

The runtime owns storage, the model process and typed actions. Guests share the device's model resources. Each has its own workspace, local history and reduced policy. The resident agent runs in user space. [Policy](POLICY.md) explains model restrictions and [limits](LIMITS.md) describes the isolation boundary.
