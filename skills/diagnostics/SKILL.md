---
name: diagnostics
description: Diagnose Useless OS setup status codes, authentication failures, missing tools and inference limits without changing device policy.
---

# Read the failure before retrying

Collect only the profile name, intended origin, failing step, status and sanitized version information. Exclude credentials, raw device responses and Docker environment dumps.

| Signal | Next step |
| --- | --- |
| `connection_failed` | Check the approved URL, tunnel and container state. On first boot retry connection up to three times with a short delay. |
| `port_unavailable` | Choose another unused loopback port for a fresh install. Leave the existing listener alone. |
| `docker_failed` or `build_failed` | Check the local engine, registry access, credential helper, disk and dependency downloads. Use the [manual Core build](../../docs/DOCKER.md#build-core) for detailed diagnostics. |
| `tls_required`, `tls_failed`, `invalid_origin` or `http_3xx` | Stop. Have the operator verify the origin, certificate or tunnel. Never bypass TLS. |
| `needs_approval` or `existing_credentials_required` | Follow [authentication](../authentication/SKILL.md). |
| `caller_rejected`, `reader_rejected`, `http_401` or `http_403` | Stop retries. Have the operator check revocation and scope. |
| `check_evaluation_scope` or `evaluation_disabled` | Confirm the requested scope and collection decision with the operator. |
| `missing_tools`, `action_failed` or `readback_failed` | Inspect the allowed tools and [capacity](../../docs/architecture.md#capacity-ranks). Report `possible_probe` if present and preserve uncertain files. Do not broaden policy. |
| `device_changed`, `profile_mismatch`, `unsafe_profile` or a Docker mismatch | Stop and use [recovery](../recovery/SKILL.md). Never send tokens to a different device. |

For `stub`, `unavailable` or `unverified` inference, report tool readiness separately. Refer model work to the [provider checks](../../docs/LLM.md#readiness). For unknown errors stop and report the code.
