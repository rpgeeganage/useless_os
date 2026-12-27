"""Run or reconnect to one approved program through the paired agent API."""
import argparse
import json
import re
import sys
import time

from .submit import Device, ISOLATION


def request(device, name, body, isolation, timeout):
    """Negotiate, pin and submit once. A lost reply is recovered by name."""
    if not isinstance(body, dict) or not isinstance(body.get("program"), str):
        raise ValueError("supply the approved program")
    info = device.call("factory.negotiate", target=body["program"])
    if info.get("program") != body["program"] or info.get("isolation") != isolation:
        raise ValueError("program or isolation mismatch")
    digest = info.get("program_sha256", "")
    ready = info.get("rollout_ready", info.get("ready")) if "op" in body else info.get("ready")
    backup = body.get("op") in ("service-backup", "service-verify", "service-restore")
    if backup or body.get("op") in ("service-stop", "service-status"):
        ready = info.get("service_control_ready", ready)
    if (not ready or not digest or not re.fullmatch("[0-9a-f]{64}", digest)
            or body.get("program_sha256", digest) != digest or body.get("isolation", isolation) != isolation):
        raise ValueError("program blocked or changed")
    if (body.get("deploy") or "op" in body) and not info.get("delivery"):
        raise ValueError("delivery unavailable")
    if body.get("op") in ("request", "service-start", "service-stop", "service-status") and not info.get("service"):
        raise ValueError("service unavailable")
    if backup and body["op"] not in (info.get("service") or {}).get("operations", []):
        raise ValueError("backup operation not enabled")
    if "op" not in body:
        for k, spec in info["pipelines"].items():
            if spec.get("files_required") and not body.get("files", {}).get(k):
                raise ValueError("file proposal required for " + k)
    action = "factory.rollout" if "op" in body else "factory.objective"
    data = dict(body, program_sha256=digest, isolation=isolation)
    result = device.call(action, target=name, text=json.dumps(data, separators=(",", ":")))
    return wait(device, name, result, timeout, body["program"])


def wait(device, name, result, timeout, program=None):
    deadline = time.monotonic() + timeout
    while True:
        if result is None:
            result = device.call("factory.progress", target=name)
        if result.get("name") != name or (program and program != result.get("program")):
            raise RuntimeError("unexpected operation")
        if result["status"] in ("failed", "completed") or time.monotonic() >= deadline:
            return result
        if result["status"] not in ("waiting", "queued", "running"):
            raise RuntimeError("unknown operation state")
        time.sleep(1)
        result = None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("history","list", "check", "submit", "progress", "schedule", "memory"))
    parser.add_argument("target", nargs="?")
    parser.add_argument("--isolation", choices=ISOLATION)
    parser.add_argument("--schedule", choices=("start", "stop", "status", "prune"), default="status")
    parser.add_argument("--wait", type=int, default=60)
    args = parser.parse_args()
    if args.command not in ("list", "history") and not args.target:
        parser.error("a target is required")
    if args.command == "submit" and not args.isolation:
        parser.error("repeat the approved isolation")
    device = Device.from_env()
    if args.command == "submit":
        result = request(device, args.target, json.load(sys.stdin), args.isolation, args.wait)
    elif args.command == "history":
        result = device.call("factory.progress")
    elif args.command == "progress":
        result = wait(device, args.target, None, args.wait)
    elif args.command == "schedule":
        result = device.call("factory.schedule", target=args.target, text=args.schedule)
    elif args.command == "memory":
        result = device.call("factory.memory", target=args.target)
    else:
        result = device.call("factory.negotiate", **({"target": args.target} if args.target else {}))
    print(json.dumps(result, ensure_ascii=False))
    if isinstance(result, dict) and (result.get("status") == "failed" or result.get("ready") is False):
        sys.exit(1)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, RuntimeError, KeyError, TypeError) as exc:
        sys.exit(f"{type(exc).__name__}. Check the approved program. After an uncertain send, use progress with the same name.")
