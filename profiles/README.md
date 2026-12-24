# Choose a build profile

[Useless OS](../README.md) · [Docs](../docs/INDEX.md) · [Docker build](../docs/DOCKER.md#build) · [Policy](../docs/POLICY.md)

**Use development to explore the machine. Choose bench to test a narrow job.** Pick the signing inputs before first boot. Choose an inference mode separately.

| Build | Policy and prompt | Signed model | How to select it |
| --- | --- | --- | --- |
| Development host | [Host policy](../trusted/policy.json) · [Development prompt](../trusted/prompt.md) | [Stub](../trusted/llm.json) | [Boot a private copy](../docs/LEARN.md#1-what-this-os-is) |
| Development Core | [Image policy](../image/policy.json) · Development prompt | [None](../image/llm.core.json) | [Dockerfile.core](../image/Dockerfile.core) |
| Development Local | Image policy · Development prompt | [Qwen](../image/llm.json) | [Dockerfile](../image/Dockerfile) with the pinned model |
| Bench | [Bench policy](bench/policy.json) · [Investigation prompt](bench/prompt.md) | [Local Qwen](bench/llm.json) | Regular Dockerfile with `--build-arg USELESS_PROFILE=bench` |

**Core** can read the disk without downloading any weights. **Local** runs Qwen on the device. **Remote** is a provider setting on a permitted development build. Check [contexts and modes](../docs/LLM.md#manifest) and [policy, guest counts and network access](../docs/POLICY.md#bench-and-development) before a trial.

## What selection changes

[The selector](../image/select-profile.sh) runs during the build, before the device creates its owner key. It rejects an unknown profile. Bench requires `policy.json` and `prompt.md`. It also replaces the manifest and skills when the corresponding `llm.json` and `skills/` exist. This branch supplies a bench manifest and inherits the development skill files.

The selector also recognizes `core` and can copy [its manifest](core/llm.json). The regular Dockerfile still copies the engine and checks the GGUF. Use [the Core build](../docs/DOCKER.md#build-core) to omit those files. The Core Dockerfile rejects bench.

A skill can still describe a disabled action. The [twelve bench actions](../docs/POLICY.md#bench-and-development) determine what can run. The [stub manifest](bench/llm.stub.json) is a test fixture. The bench driver list allows only `llama.cpp`.

## Keep the profiles separate

- Build each profile under its own image tag. Changing a runtime environment variable cannot replace the files baked into an image.
- Give each device its own home **and** a private copy of its trusted directory. `init` writes `bundle.sig` beside the inputs.
- Before a network trial, follow [local bench enrollment](../docs/DOCKER.md#enroll-bench-callers). A successful image build alone tells you nothing about authenticated report retrieval.
