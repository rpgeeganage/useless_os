"""Run or reconnect to one approved program through the paired agent API."""
import argparse
from hashlib import sha256
import http.client
import json
import os
from pathlib import Path
import re
import sys
import time

from .submit import Device, ISOLATION, completion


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
    if body.get("deploy") and info.get("storage_ready") is False:
        raise ValueError("service database unavailable")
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


def objective_once(device, journal, key, binding, body, isolation, max_seconds):
    """Preflight and submit one bounded, non-deploying objective. Repeats only poll."""
    if set(body) != {"program", "goal", "program_sha256"} or type(max_seconds) is not int or max_seconds < 1:
        raise ValueError("bounded objective required")
    path = Path(journal)
    name = "ticket-" + sha256(json.dumps([key, binding]).encode()).hexdigest()[:32]
    record = path / (sha256(json.dumps(key).encode()).hexdigest() + ".json")
    expected = {"name": name, "binding": binding}
    if record.exists():
        if json.loads(record.read_text()) != expected:
            raise ValueError("objective binding changed")
        return wait(device, name, None, 0, body["program"])
    data = {**body, "isolation": isolation, "deploy": False, "constraints": {"max_seconds": max_seconds}}
    text = json.dumps(data, separators=(",", ":"))
    plan = device.call("factory.negotiate", target=body["program"], text=text)
    if (not isinstance(plan, dict) or plan.get("simulation") is not True or plan.get("ready") is not True
            or plan.get("program") != body["program"] or plan.get("isolation") != isolation
            or plan.get("program_sha256") != body["program_sha256"]
            or (plan.get("plan") or {}).get("delivery") is not False):
        raise ValueError("objective blocked or changed")
    path.mkdir(parents=True, exist_ok=True, mode=0o700)
    fd = os.open(record, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(fd, "w") as handle:
        handle.write(json.dumps(expected))
        handle.flush()
        os.fsync(handle.fileno())
    try:
        result = device.call("factory.objective", target=name, text=text)
    except (OSError, http.client.HTTPException, RuntimeError):
        result = None
    return wait(device, name, result, 0, body["program"])


def recovery(device, name):
    """Read whether a durable operation settled. Never replays it."""
    view = device.call("factory.progress", target=name, text="recovery")
    if (not isinstance(view, dict) or view.get("operation") != name
            or view.get("effects") not in ("settled", "pending", "unknown")):
        raise RuntimeError("unexpected recovery status")
    return view


def incident(device, program_name):
    """Read the delivery state of this caller's incident."""
    view = device.call("factory.progress", target=program_name, text="incident")
    if not isinstance(view, dict) or view.get("program") != program_name or not isinstance(view.get("incident"), str):
        raise RuntimeError("unexpected incident status")
    return {**view, "received": view.get("delivery") == "delivered"}


def wait(device, name, result, timeout, program=None):
    deadline = time.monotonic() + timeout
    while True:
        if result is None:
            result = device.call("factory.progress", target=name)
        if not isinstance(result, dict) or result.get("name") != name or (program and program != result.get("program")):
            raise RuntimeError("unexpected operation")
        if result.get("status") in ("failed", "completed", "cancelled"):
            return result
        if result.get("status") not in ("waiting", "queued", "running", "cancellation_requested"):
            raise RuntimeError("unknown operation state")
        if time.monotonic() >= deadline:
            return result
        time.sleep(1)
        result = None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("documentation", "knowledge", "watch", "plan", "history","list", "check", "submit", "progress", "cancel", "schedule", "memory", "recovery", "incident"))
    parser.add_argument("target", nargs="?")
    parser.add_argument("--isolation", choices=ISOLATION)
    parser.add_argument("--schedule", choices=("start", "stop", "status", "prune"), default="status")
    parser.add_argument("--wait", type=int, default=60)
    args = parser.parse_args()
    if args.command not in ("list", "history") and not args.target:
        parser.error("a target is required")
    if args.command == "submit" and not args.isolation:
        parser.error("repeat the approved isolation")
    if args.wait < 0:
        parser.error("wait must be nonnegative")
    device = Device.from_env()
    if args.command == "documentation":
        result=device.call("factory.progress",target=args.target,text="documentation")
        if result.get("operation")!=args.target or not result.get("markdown"):
            raise RuntimeError("verified documentation unavailable")
    elif args.command == "recovery":
        result = recovery(device, args.target)
    elif args.command == "incident":
        result = incident(device, args.target)
    elif args.command == "knowledge":
        result=device.call("factory.memory",target=args.target,text='{"program":true}')
    elif args.command == "watch":
        result=device.call("factory.progress",target=args.target,text=json.dumps({"wait_seconds":min(args.wait,20)}))
        if result.get("name")!=args.target or result.get("event") not in ("completed","failed","cancelled","pending","intervention"):
            raise RuntimeError("unexpected notification")
    elif args.command == "plan":
        result=device.call("factory.negotiate",target=args.target,text=json.dumps(json.load(sys.stdin)))
        if result.get("simulation") is not True:
            raise RuntimeError("planning unavailable")
    elif args.command == "submit":
        result = request(device, args.target, json.load(sys.stdin), args.isolation, args.wait)
    elif args.command == "history":
        result = device.call("factory.progress")
    elif args.command == "progress":
        result = wait(device, args.target, None, args.wait)
    elif args.command == "cancel":
        result = wait(device, args.target, device.call("factory.cancel", target=args.target, text="objective"), args.wait)
    elif args.command == "schedule":
        result = device.call("factory.schedule", target=args.target, text=args.schedule)
    elif args.command == "memory":
        result = device.call("factory.memory", target=args.target)
    else:
        result = device.call("factory.negotiate", **({"target": args.target} if args.target else {}))
    if args.command in ("submit", "progress", "cancel", "watch"):
        outcome, code = completion(result, args.wait, operation=True)
        print(json.dumps(dict(result, outcome=outcome), ensure_ascii=False))
        return code
    print(json.dumps(result, ensure_ascii=False))
    return int(isinstance(result, dict) and (result.get("status") == "failed" or result.get("ready") is False))


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (ValueError, OSError, http.client.HTTPException, RuntimeError, KeyError, TypeError) as exc:
        print(json.dumps({"outcome": "unknown", "error": type(exc).__name__,
                          "next": "Check the approved program. After an uncertain send, use progress with the same name."}),
              file=sys.stderr)
        sys.exit(2)
