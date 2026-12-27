"""JSON application interface for paired agents. Input and output are one JSON object."""
import argparse
import json
import sys

from . import pool, program, provision, scaffold, submit


def objective(name, payload):
    goal = payload["objective"]
    if not isinstance(goal, str) or not goal.strip() or len(goal.encode()) > 4096:
        raise ValueError("invalid objective")
    if type(payload.get("deploy", False)) is not bool:
        raise ValueError("deploy must be boolean")
    body = dict(program=name, goal=goal, deploy=payload.get("deploy", False))
    for key in ("files", "constraints", "program_sha256", "isolation"):
        if key in payload:
            body[key] = payload[key]
    if payload.get("starter") is True:
        if "files" in body:
            raise ValueError("cannot combine starter and files")
        kind = provision.select(goal)
        code = scaffold.example(kind, name)[0]
        body["files"] = {name: {"worker.py": code}}
    return body


def inspect(device, name, payload, plan=False):
    args = {"target": name}
    if plan:
        args["text"] = json.dumps(objective(name, payload))
    info = device.call("factory.negotiate", **args)
    if (info.get("program") != name or payload.get("environment") not in provision.ENVIRONMENTS
            or info.get("environment") != payload["environment"] or info.get("isolation") != payload.get("isolation")
            or not info.get("program_sha256") or payload.get("program_sha256", info["program_sha256"]) != info["program_sha256"]
            or (plan and info.get("simulation") is not True)):
        raise ValueError("program, environment or isolation changed")
    return info


def choose(name, request):
    """Rank only eligible profiles. Selection is read-only. Pin the chosen profile before sending."""
    profiles = request["profiles"]
    if (not isinstance(profiles, list) or not 1 <= len(profiles) <= 16
            or not request.get("program_sha256") or request.get("isolation") not in set(submit.ISOLATION) - {"managed"}):
        raise ValueError("explicit isolation, program pin and enrolled profiles required")
    eligible = []
    for profile in profiles:
        try:
            binding = pool.pairing(profile)
            device = pool.connect(profile, binding)
            # Verify the authority, environment and workflow before sharing an objective.
            approved = inspect(device, name, request)
            if (approved["ready"] is not True or not approved["storage_ready"]
                    or approved["lifecycle"] != "enabled" or approved["backend"] != submit.ISOLATION[request["isolation"]]):
                continue
            info = inspect(device, name, request, True)
            needs = info["plan"]["estimate"]
            available = info["resources"]
            if info["ready"] is not True or not info["storage_ready"] or info["lifecycle"] != "enabled":
                continue
            if info["backend"] != submit.ISOLATION[request["isolation"]]:
                continue
            if any(needs[key] is None or needs[key] > available[resource]
                   for key, resource in (("memory_mib", "ram_mib"), ("cpu", "cpu"), ("disk_mib", "free_mib"))):
                continue
            eligible.append((available["parallel_jobs"], available["free_mib"], profile))
        except pool.ERRORS:
            continue
    return {"ready": bool(eligible), "profile": max(eligible)[2] if eligible else None,
            "eligible": len(eligible), "program_sha256": request["program_sha256"], "submitted": False}


def operate(device, action, name, request, timeout=0):
    if not isinstance(request, dict) or not pool.valid(name):
        raise ValueError("invalid program or request")
    if action == "select":
        return choose(name, request)
    if action == "targets":
        return device.call("factory.metrics", text=json.dumps(request))
    plan = action in ("plan", "create", "upgrade")
    info = inspect(device, name, request, plan)
    if action in ("inspect", "plan"):
        return info
    pin = info["program_sha256"]
    if action in ("suspend", "resume", "retire"):
        if request.get("program_sha256") != pin:
            raise ValueError("repeat the inspected program pin")
        result = device.call("factory.schedule", target=name, text=action + ":" + pin)
        if result.get("state") != {"suspend": "suspended", "resume": "enabled", "retire": "retired"}[action]:
            raise RuntimeError("inspect lifecycle before retrying")
        return result
    if action == "configure":
        if request["schedule"] not in ("start", "stop", "status") or request.get("program_sha256") != pin:
            raise ValueError("choose a pinned schedule action")
        result = device.call("factory.schedule", target=name, text=request["schedule"])
        return {"ready": not result.get("blocked"), "schedule": result}
    if plan:
        if not info["ready"] or not info["storage_ready"]:
            return dict(info, ready=False)
        body = objective(name, request)
    elif action == "operate":
        body = dict(request["operation"], program=name)
        if not body.get("op"):
            raise ValueError("rollout operation required")
    else:
        raise ValueError("unknown application action")
    if not pool.valid(request["name"]):
        raise ValueError("unique operation name required")
    body["program_sha256"] = pin
    result = program.request(device, request["name"], body, request["isolation"], timeout)
    outcome, _ = submit.completion(result, timeout, operation=True)
    return dict(result, outcome=outcome)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("list", "select", "inspect", "plan", "create", "upgrade", "operate",
                                           "configure", "suspend", "resume", "retire", "targets"))
    parser.add_argument("program", nargs="?")
    parser.add_argument("--wait", type=int, default=0)
    args = parser.parse_args()
    if args.wait < 0 or (not args.program and args.action not in ("list", "targets")):
        parser.error("check program name and wait time")
    try:
        device = None if args.action == "select" else submit.Device.from_env()
        if args.action == "list":
            result = device.call("factory.negotiate")
        else:
            result = operate(device, args.action, args.program or "metrics", json.load(sys.stdin), args.wait)
        print(json.dumps(result))
        if "outcome" in result:
            return submit.completion(result, args.wait, operation=True)[1]
        return 2 if result.get("ready") is False else 0
    except pool.ERRORS as exc:
        print(json.dumps({"outcome": "unknown", "error": type(exc).__name__,
                          "next": "read progress with the original operation name before retrying"}))
        return 2


if __name__ == "__main__":
    sys.exit(main())
