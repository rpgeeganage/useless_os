"""Activate a signed single-file worker for on-demand sandbox use on an approved target."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import secrets
import subprocess
import sys

from scripts import agent_setup
from . import pool, submit

VERIFIER = Path(__file__).resolve().parents[2] / "target/debug/examples/verify_factory"


def config(root, target):
    if not pool.valid(target):
        raise ValueError("invalid target")
    path = root / (target + ".target.json")
    agent_setup.private(path)
    cfg = json.loads(path.read_bytes())
    validate(cfg)
    return cfg


def validate(cfg):
    if (not pool.valid(cfg["pipeline"]) or set(cfg["health"]) != {"input", "expect"} or cfg["isolation"] not in submit.ISOLATION
            or cfg["isolation"] == "managed" or cfg["source_isolation"] not in submit.ISOLATION
            or not all(re.fullmatch(agent_setup.HEX, cfg[k]) for k in
                       ("public_key", "scope_sha256", "workflow_sha256"))
            or not all(isinstance(cfg["health"][key], str) and len(cfg["health"][key]) <= 2048
                       for key in ("input", "expect"))):
        raise ValueError("incomplete target policy")
    for key in ("source", "destination"):
        if list(pool.pairing(cfg[key])) != cfg[key + "_pin"]:
            raise ValueError("target enrollment changed")


def bind(root, target, policy):
    """Run locally by the controller owner. A paired device cannot install a policy."""
    if not pool.valid(target) or set(policy) != {
        "source", "destination", "isolation", "source_isolation", "pipeline", "public_key",
        "scope_sha256", "workflow_sha256", "health"
    }:
        raise ValueError("expected an approved target policy")
    cfg = dict(policy)
    for role in ("source", "destination"):
        cfg[role + "_pin"] = list(pool.pairing(cfg[role]))
    validate(cfg)
    with pool.locked(root, target + ".lock"):
        path = root / (target + ".target.json")
        if path.exists() or (root / (target + ".active.json")).exists():
            raise ValueError("target already bound")
        agent_setup.save(path, cfg)
    return {"target": target, "bound": True}


def device(cfg, role):
    profile = cfg[role]
    pin = pool.pairing(profile)
    if list(pin) != cfg[role + "_pin"]:
        raise ValueError("device mismatch")
    return pool.connect(profile, pin)


def verify(cfg, package):
    packet = package["packet"]
    checked = subprocess.run([str(VERIFIER), package["job"], cfg["public_key"]], timeout=10,
                             input=json.dumps(packet), capture_output=True, text=True)
    if checked.returncode:
        raise ValueError("signature or artifact check failed")
    receipt = json.loads(checked.stdout)
    if (receipt["signature_verified"] is not True or receipt["artifact_sha256"] != package["digest"]
            or receipt["isolation"] != cfg["source_isolation"]
            or any(receipt[k] != cfg[k] for k in ("pipeline", "scope_sha256", "workflow_sha256"))):
        raise ValueError("unapproved evidence")
    code = packet["files"].get("worker.py")
    if (not isinstance(code, str) or list(packet["files"]) != ["worker.py"]
            or hashlib.sha256(code.encode()).hexdigest() != receipt["worker_sha256"]
            or packet["sbom"]["metadata"]["component"]["name"] != "worker.py"):
        raise ValueError("require a signed standalone worker.py")
    return code


def run(cfg, package, probe):
    code = verify(cfg, package)
    name = "delivery-" + secrets.token_hex(10)
    try:
        report = submit.run(device(cfg, "destination"), name,
                            {"python": code, "isolation": cfg["isolation"], "input": probe["input"], "expect": probe["expect"]}, 240)
    except pool.ERRORS:
        raise RuntimeError("inspect original destination job " + name) from None
    if (report.get("cleanup") != "clear" or report["status"] not in ("completed", "failed")
            or report.get("source_sha256") != hashlib.sha256(code.encode()).hexdigest()):
        raise RuntimeError("inspect original destination job " + name)
    return {"job": name, "healthy": report["status"] == "completed" and report["verified"] is True,
            "cleanup": report["cleanup"], "output": report.get("output")}


def operate(root, target, action, job=None, digest=None, probe=None):
    cfg = config(root, target)
    state_file = root / (target + ".active.json")
    with pool.locked(root, target + ".lock"):
        state = {}
        if state_file.exists():
            agent_setup.private(state_file)
            state = json.loads(state_file.read_bytes())
        current = state.get("current")
        if action == "status":
            return {slot: package["digest"] if package else None for slot, package in state.items()}
        if action == "invoke":
            if (not current or not isinstance(probe, dict) or set(probe) != {"input", "expect"}
                    or not all(isinstance(v, str) for v in probe.values())):
                raise ValueError("require an active worker and input and expect strings")
            return run(cfg, current, probe)
        if action == "promote":
            if not pool.valid(job) or not re.fullmatch(agent_setup.HEX, digest or ""):
                raise ValueError("supply the verified source job name and artifact digest")
            packet = submit.collect_evidence(device(cfg, "source"), job)
            candidate = {"job": job, "digest": digest, "packet": packet}
        elif action == "check":
            candidate = current
        elif action == "rollback":
            candidate = state.get("previous")
        else:
            raise ValueError("unsupported operation")
        if not candidate:
            raise ValueError("no saved worker for operation")
        report = run(cfg, candidate, cfg["health"])
        attempts = [report["job"]]
        if not report["healthy"] and action == "check" and state.get("previous"):
            candidate = state["previous"]
            report = run(cfg, candidate, cfg["health"])
            attempts.append(report["job"])
            action = "rollback"
        if report["healthy"] and (not current or current["digest"] != candidate["digest"]):
            agent_setup.save(state_file, {"current": candidate, "previous": current})
            current = candidate
        return {"operation": action, "healthy": report["healthy"], "jobs": attempts,
                "current": current["digest"] if current else None}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target")
    parser.add_argument("action", choices=("bind", "promote", "status", "invoke", "check", "rollback"))
    parser.add_argument("--job")
    parser.add_argument("--digest")
    args = parser.parse_args()
    try:
        if args.action == "bind":
            result = bind(pool.private_root(), args.target, json.load(sys.stdin))
        else:
            result = operate(pool.private_root(), args.target, args.action, args.job, args.digest,
                             json.load(sys.stdin) if args.action == "invoke" else None)
        print(json.dumps(result))
        return 0 if result.get("healthy", True) else 1
    except (*pool.ERRORS, subprocess.SubprocessError) as exc:
        print(json.dumps({"error": str(exc) if isinstance(exc, (ValueError, RuntimeError)) else type(exc).__name__}))
        return 2


if __name__ == "__main__":
    sys.exit(main())
