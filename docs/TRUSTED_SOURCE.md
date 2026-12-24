# What the device signs

[Useless OS](../README.md) · [Docs](INDEX.md) · [State](STATE.md) · [Models](LLM.md)

**Keep the device home and its trusted directory together.** The home holds the private key. The trusted directory holds the signed files **and their signature**. Two independent homes pointed at the same writable inputs can replace each other's signatures.

## Pin

`init` stores the trusted path in `config.json`. A relative `--trusted` value is joined to the current working directory. The runtime stores a path like this without resolving it to a canonical path.

```json
{
  "trusted_dir": "/absolute/path/to/trusted",
  "owner_pub": "<hex owner public key>"
}
```

The global `--trusted` flag chooses the directory at `init`. Later `sign`, `boot` and `llm-update` use the pinned path. For experiments, [make an isolated copy](LEARN.md#1-what-this-os-is) before initializing.

## Files

| Path relative to the pinned directory | What it controls |
| --- | --- |
| `prompt.md` | Instructions the resident agent starts with |
| `policy.json` | Allowed actions, filesystem labels, network hosts, driver list and guest maximum |
| `llm.json` | Driver, relative model path, expected hash and runtime settings |
| `skills/<name>/SKILL.md` and companion files | Catalog, guidance and supporting material |
| Model file | Weights checked against the manifest for local and stub drivers. The Core image needs no weights. |
| `bundle.sig` | Signature written by `init` or `sign` |

## Verification

The loader checks the policy, driver, skill pack and manifest. For a local model it verifies the weights against `model.sha256`. The signed bundle includes the manifest that pins that hash. Whitespace edits to signed JSON change the signed bytes. [Bundle format](HOW_IT_WORKS.md#5-bundle-hash-and-signature) · [Loader](../src/bundle.rs)

## Fail closed

A missing or invalid input cannot become the active candidate. On first boot a bad signature or mismatched model can fail directly. On an established device, a failed candidate can leave a valid older generation available. Never use a successful exit code alone to decide which version is active.

## Recovery

| What you see | Meaning | Next check |
| --- | --- | --- |
| `booted <hash>` | The selected candidate installed normally | Compare the hash to the expected signed bundle. |
| `recovered <hash> (<reason>)` | A saved signed bundle was installed after a failure | Read `mind/recovery.json` and confirm the active hash. Investigate the rejected inputs. |
| Error or `safe stop` | Verification, staging, compatibility or driver checks prevented a normal start | Keep the evidence and inspect the input paths and recovery record before retrying. |

[Generation selection](../src/generation.rs) checks the previous saved generation before the current one when attempting recovery. Incompatible data stops boot. `vault.prev/` is a separate copy of the former vault. It does not select the generation or restore user data.

## After boot

Actions load installed files from the vault. Keep it private. [The action loader](../src/gate.rs) does not repeat the original signature check on each request.

To change inputs deliberately, review the pinned directory, stop active work and run `sign` against the correct home. Record the printed hash. Run `boot` for a full change or [update just the model](LLM.md#update-path). Verify the active hash with `status` and inspect `llm-status` before resuming. Signing unknown changes would authorize them.

The signing source is a local directory. The operator can [select a remote provider](LLM.md#configure-remote) on development without replacing the signed inputs. Compare the installed driver with the active mode when diagnosing a model change.
