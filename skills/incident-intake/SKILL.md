---
name: incident-intake
description: Convert an authenticated alert, failing test or incident feed into a deduplicated factory proposal. Use for monitor redelivery without publication.
---

# Turn an incident into a proposal

Use the upstream system’s authenticated identity and trusted routing rules. Bind `PIPELINE` outside the event. [Check eligibility](../factory-preflight/SKILL.md) and confirm the event is enabled. Stop if its source is unknown, the incident originated from this remediation job or the message contains credentials or customer data.

Feed [the adapter](../../examples/factory/events.py) one JSON object per line on stdin. Include only `id` (stable upstream incident identifier), `event` (`alert`, `test_failure` or `github_issue`) and `signal` (a sanitized summary of observed behavior). Limit the ID to 256 UTF-8 bytes and signal to 4096 bytes.

```sh
python3 -B -m examples.factory.events "${PIPELINE:?Set PIPELINE}"
```

Keep each returned name. Reuse the original ID and identical content on redelivery. On a conflict inspect the existing job. Poll `factory.status` with the submitting identity. Verify the proposal through [verify-change](../verify-change/SKILL.md). Return failed checks, attempt count, verification and cleanup to the requesting monitor. Never call `factory.publish` for an event, create an equivalent publication job or turn its response into another event.
