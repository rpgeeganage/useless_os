# Trusted source

Useless OS loads prompt, policy, skills, LLM manifest, and model only from one pinned directory.

```mermaid
flowchart LR
  Trust["Pinned trusted directory"] --> Sign["init or sign"]
  Sign --> Boot["boot verifies signature"]
  Boot --> Vault["vault copy"]
  Vault --> Actions["later mind actions"]
```

## Pin

`init` stores the trusted path in `config.json`. A relative `--trusted` value is joined to the current working directory. The stored path is not canonicalized:

```json
{
  "trusted_dir": "/absolute/path/to/trusted",
  "owner_pub": "<hex owner public key>"
}
```

The mind cannot change this file through `useless do`.

## Files

| File | Writer |
|---|---|
| `prompt.md` | Human or later owner tool |
| `policy.json` | Human or later owner tool |
| `llm.json` | Human or later owner tool |
| `skills/<name>/SKILL.md` | Human or later owner tool |
| model file named by `llm.json` | Image build or owner update |
| `bundle.sig` | `useless init` or `useless sign` |

## Verification

Boot and `llm-update` load the trusted files, check the model SHA-256, rebuild the bundle hash, and check the signature with `owner_pub`. A successful boot writes those verified bytes into the vault.

The private key is used only by `init` and `sign`. It lives in `owner.key`.

## Fail closed

Verification fails when:

- the trusted directory is missing a required file
- the policy or LLM manifest does not validate
- a skill is not a directory with a valid `SKILL.md`
- the model hash does not match
- the driver is unknown or not allowed by policy
- the signature is missing
- the signature does not match the current bytes and owner key

## After boot

Actions read the vault, not the live trusted directory. Editing the trusted model after boot does not change `mind.ask` until `llm-update` or `boot` succeeds.

A bad edit plus a failed `boot` leaves the previous vault in place if one already existed.

## What is not a trusted source yet

This cut does not fetch from a phone or HTTPS endpoint. A local directory stands in for that later source. The signature, model hash, and pin are the trust mechanism.
