---
name: installation
description: Provision a fresh local Useless OS Core device from a reviewed Git revision when an external agent has explicit Docker access.
---

# Install Core on this host

If a device already exists, go straight to [connection](../connection/SKILL.md). For a new computer confirm that building an image, downloading build dependencies and allocating persistent Docker volumes are authorized. Docker access gives substantial control of the host. Keep an untrusted agent on a separate client.

Run from the checkout root. Check that `plan` reports a local Linux engine on amd64 or arm64. Compare the full commit ID with the operator's chosen revision. Stop on a mismatch. Set `REVISION` to that reviewed ID. Use a free loopback port and an unused profile. Here and in the other skills `scout` is an example.

```sh
python3 -B scripts/agent_setup.py plan
python3 -B scripts/agent_setup.py docker --profile scout --revision "$REVISION" --port 8787
```

Record the returned container, image ID, volume names and URL. Wait for boot, then [connect](../connection/SKILL.md). A running container alone does not prove a working device. The helper rechecks a matching running container. Stop on any mismatch or orphaned volume. Never remove, repurpose or reinitialize state.

Core runs direct tools without model weights. For image-only requests, choose [Docker build](../build-docker/SKILL.md), [bootable image build](../build-images/SKILL.md), [registry pull](../pull-core/SKILL.md) or [release download](../download-release/SKILL.md) instead of provisioning. Leave disk flashing, public exposure and model configuration to the operator.
