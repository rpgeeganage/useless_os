# Build profiles

The development image keeps `trusted/` and `image/policy.json`.

A bench image is selected only with `--build-arg USELESS_PROFILE=bench`. That build copies `profiles/bench/policy.json` and `profiles/bench/prompt.md` over the trusted inputs before first-boot signing.

The bench profile lives in `profiles/bench/`. `llm.json` names the llama.cpp driver. `llm.stub.json` is a fixture-only stub manifest and is not copied into a signed bench image. A bench build still fails closed if `policy.json` or `prompt.md` is missing.

A profile switch must never overwrite an existing device home or silently re-sign it. See [Docker](../docs/DOCKER.md).
