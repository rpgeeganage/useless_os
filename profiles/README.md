# Choose a build profile

[Useless OS](../README.md) · [Docs](../docs/INDEX.md) · [Docker build](../docs/DOCKER.md#build) · [Policy](../docs/POLICY.md)

**Use development to explore the machine. Choose bench to test a narrow job.** In both cases the selected files become the inputs to first-boot signing.

| Input | Development host | Development image | Bench image |
| --- | --- | --- | --- |
| Policy | [Host](../trusted/policy.json) | [Image](../image/policy.json) | [Bench](bench/policy.json) |
| Prompt | [Development](../trusted/prompt.md) | Same as host | [Investigation](bench/prompt.md) |
| Driver and context | [Stub · 8,192](../trusted/llm.json) | [Qwen · 32,768](../image/llm.json) | [Qwen · 16,384](bench/llm.json) |
| Guest limit | 3 | 3 | 0 |
| Fetch allow list | `*` | `*` | Empty |
| Selection | Default `trusted/` | Default Docker build | `--build-arg USELESS_PROFILE=bench` |

## What selection changes

[The selector](../image/select-profile.sh) runs during the build, before the device creates its owner key. It rejects an unknown profile. Bench requires `policy.json` and `prompt.md`. It also replaces the manifest and skills when the corresponding `llm.json` and `skills/` exist. This branch supplies a bench manifest and inherits the development skill files.

A skill can still describe a disabled action. The [twelve bench actions](../docs/POLICY.md#bench-and-development) determine what can run. The [stub manifest](bench/llm.stub.json) is a test fixture. The bench driver list allows only `llama.cpp`.

## Keep the profiles separate

- Build each profile under its own image tag. Changing a runtime environment variable cannot replace the files baked into an image.
- Give each device its own home **and** a private copy of its trusted directory. `init` writes `bundle.sig` beside the inputs.
- Before a network trial, read the [bench enrollment limitation](../docs/LIMITS.md#restricted-bench-profile). A successful image build alone tells you nothing about authenticated report retrieval.
