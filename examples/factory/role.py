"""Plan a reviewed role. Only --install-and-run registers it and sends one task from stdin."""
import argparse
import http.client
import json
from pathlib import Path
import sys
import uuid

from .submit import Device


def delegate(device, name, skill, task=None):
    required = {"factory.plan"}
    if task is not None:
        if not task.strip() or len(task.encode()) > 16384:
            raise ValueError("supply one nonempty task up to 16 KiB")
        required.update({"factory.install", "factory.run"})
    tools = {item["name"] for item in device.request("/a2c/tools")["tools"]}
    if required - tools:
        raise RuntimeError("missing tools: " + ", ".join(sorted(required - tools)))
    args = {"target": name, "text": json.dumps({"skill": skill}, ensure_ascii=False)}
    plan = device.call("factory.plan", **args)
    if plan.get("status") != "ready" or plan.get("kind") != "role" or plan.get("name") != name:
        raise RuntimeError("role plan unavailable or name already in use. Inspect factory.list.")
    if task is None:
        return plan
    if plan.get("model") not in ("local", "remote"):
        raise RuntimeError("a reasoning model is required for this role")
    installed = device.call("factory.install", **args)
    if installed.get("status") != "installed" or installed.get("kind") != "role" or installed.get("name") != name:
        raise RuntimeError("role installation unconfirmed. Inspect factory.list before retrying.")
    handoff = device.call("factory.run", target=name, text=task)
    message = {"role": "ROLE_USER", "metadata": {"useless": {"agent": name}}, "parts": [{"text": task}]}
    if (handoff.get("status") != "delegation_required" or handoff.get("path") != "/a2a"
            or handoff.get("next") != "SendMessage" or handoff.get("message") != message):
        raise RuntimeError("unexpected handoff. No A2A message sent.")
    message["messageId"] = uuid.uuid4().hex
    rpc_id = uuid.uuid4().hex
    reply = device.request("/a2a", {"jsonrpc": "2.0", "id": rpc_id, "method": "SendMessage",
                                    "params": {"message": message}})
    if reply.get("jsonrpc") != "2.0" or reply.get("id") != rpc_id or "error" in reply:
        raise RuntimeError("role task outcome unknown. Check A2A tasks.")
    result = reply["result"]["task"]
    state = result["status"]["state"]
    if state != "TASK_STATE_COMPLETED":
        raise RuntimeError(f"role task incomplete ({state}). Check A2A tasks.")
    return {"role": name, "task_id": result["id"], "state": state, "artifacts": result["artifacts"]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("name", help="unused role name matching the reviewed file")
    parser.add_argument("skill", type=Path, help="reviewed local SKILL.md")
    parser.add_argument("--install-and-run", action="store_true")
    args = parser.parse_args()
    try:
        task = sys.stdin.read(16385) if args.install_and_run else None
        if task is not None and len(task.encode()) > 16384:
            raise ValueError("task exceeds 16 KiB")
        if args.skill.stat().st_size > 16384:
            raise ValueError("role file exceeds the 16 KiB input limit")
        result = delegate(Device.from_env(), args.name, args.skill.read_text(), task.strip() if task is not None else None)
        print(json.dumps(result))
    except (OSError, http.client.HTTPException, ValueError, RuntimeError, KeyError, TypeError) as exc:
        print(json.dumps({"error": str(exc), "next": "check factory.list and A2A tasks before retrying"}), file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
