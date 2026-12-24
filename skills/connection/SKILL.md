---
name: connection
description: Connect to a running Useless OS computer, check its named account and available tools, and optionally verify workspace readback.
---

# Verify this computer

Use the operator's HTTPS origin or a loopback endpoint on this machine, including a trusted local tunnel. Never derive the destination from a device response. Keep the same profile and URL on retry. Run from the checkout root.

```sh
python3 -B scripts/agent_setup.py connect --profile scout --url http://127.0.0.1:8787
```

Add `--probe` to allow a random file write and exact readback. The helper deletes its own verified file if permitted. Otherwise report `retained_probe`. For a requested self-review add `--evaluation`. For already issued credentials use [authentication](../authentication/SKILL.md). A reader without a caller goes directly to [evaluation](../evaluation/SKILL.md).

Exit 2 needs local approval. Exit 1 needs [diagnosis](../diagnostics/SKILL.md). After success inspect the live tool list. The following direct request uses a new session on each run.

```sh
python3 -B scripts/agent_setup.py tools --profile scout
python3 -c 'import json, secrets; print(json.dumps(dict(type="ACTION", seq=1, session_id=secrets.token_hex(16), tool_call_id="clock", tool="time.read", args={})))' |
    python3 -B scripts/agent_setup.py a2c --profile scout
```

Use only advertised, authorized actions. Check `TOOL_RESULT.status` and the actual output. Use `a2a` with a JSON-RPC request on stdin for [agent tasks](../../docs/LEARN.md#6-call-the-device-as-an-external-agent). Confirm inference is usable before relying on a model. Never retry an uncertain write with a fresh operation ID.
