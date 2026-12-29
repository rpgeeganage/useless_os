"""Offline tools for an authorized provisioning agent. Trust only device-owned profiles."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

from . import pool, provision


def version(pin):
    match = re.fullmatch(r"([a-z0-9][a-z0-9._-]*)==([0-9]+(?:\.[0-9]+){0,4})", pin)
    if not match:
        raise ValueError("require exact numeric releases")
    name, digits = match.groups()
    parts = tuple(map(int, digits.split(".")))
    return re.sub(r"[-_.]+", "-", name), parts + (0,) * (5 - len(parts))


def updates(profile, requirements):
    """Propose only newer pins from the approved wheel map. A build still has to pass."""
    choices = {}
    for pin in profile.get("wheels", {}):
        try:
            name, number = version(pin)
        except ValueError:
            continue
        choices[name] = max(choices.get(name, ((), "")), (number, pin))
    proposed, changes, used = [], [], set()
    for line in requirements.splitlines():
        if not line.strip() or line.lstrip().startswith("#"):
            proposed.append(line)
            continue
        name, current = version(line.strip())
        if name in used:
            raise ValueError("ambiguous dependency")
        used.add(name)
        candidate, pin = choices.get(name, ((), ""))
        if candidate > current:
            changes.append({"from": line, "to": pin})
            line = pin
        proposed.append(line)
    return {"updates": changes, "requirements.txt": "\n".join(proposed) + "\n"}


def pins(profile):
    for folder, suffix in (("wheels", ".whl"), ("packs", ".tar.gz")):
        for pin in profile.get(folder, {}).values():
            if not re.fullmatch("[a-f0-9]{64}", pin):
                raise ValueError("invalid approved digest")
            yield folder + "/" + pin + suffix, pin


def cache(root, profile, folder, mode, toolchain=False, expected=None):
    """Only copy approved blobs by digest. Import never grants a new builder."""
    source, target = (folder, root) if mode == "import" else (root, folder)
    if mode not in ("audit", "import", "export"):
        raise ValueError("unknown cache operation")
    if mode == "export":
        folder.mkdir(mode=0o700)
    total = count = 0
    for relative, pin in pins(profile):
        path = provision.safe(source, relative)
        if not path.is_file() or path.stat().st_size > 40 * 1024**2:
            raise ValueError("missing or oversized dependency")
        data = path.read_bytes()
        if provision.digest(data) != pin:
            raise ValueError("dependency digest mismatch")
        if mode != "audit":
            provision.install(target, {relative: data})
        total += len(data)
        count += 1
    result = {"dependencies": count, "bytes": total}
    if toolchain:
        image = profile["image"]
        if not re.fullmatch("sha256:[a-f0-9]{64}", image) or profile["backend"] != "docker":
            raise ValueError("require a Docker image ID pinned by the device")
        if mode != "audit":
            tar = provision.safe(folder, "toolchain.tar")
            with tar.open("xb+" if mode == "export" else "rb") as stream:
                if mode == "export":
                    subprocess.run(["docker", "image", "save", image], stdout=stream, check=True)
                    stream.seek(0)
                sha = hashlib.file_digest(stream, "sha256").hexdigest()
                if mode == "import":
                    if sha != expected:
                        raise ValueError("require an independently trusted image archive digest")
                    stream.seek(0)
                    subprocess.run(["docker", "image", "load"], stdin=stream, stdout=subprocess.DEVNULL, check=True)
                result["toolchain_archive_sha256"] = sha
        actual = subprocess.check_output(["docker", "image", "inspect", "--format", "{{.Id}}", image], text=True)
        if actual.strip() != image:
            raise ValueError("toolchain mismatch")
        result["image"] = image
    return result


def rank(root, apply):
    """Refresh evidence only at an explicit maintenance boundary. Never add a specialist."""
    path = provision.safe(root, "specialists.json")
    raw = path.read_bytes()
    roster = json.loads(raw)
    scopes = list((root / "installed").glob("*"))
    if apply and any(any((scope / "pending").glob("*.json")) for scope in scopes):
        raise ValueError("wait for pending programs")
    jobs = sorted((p for scope in scopes for p in (scope / "jobs").glob("*.json")),
                  key=lambda p: p.stat().st_mtime_ns, reverse=True)
    totals = {entry["name"]: [0, 0] for entry in roster}
    for path_job in jobs[:512]:
        report = json.loads(path_job.read_bytes())["report"]
        if report.get("status") not in ("completed", "failed") or report.get("cleanup") != "clear":
            continue
        for agent in report.get("specialists", {}):
            if agent in totals:
                totals[agent][0] += 1
                totals[agent][1] += int(report["status"] == "completed" and report.get("verification") == "passed")
    for entry in roster:
        trials, accepted = totals[entry["name"]]
        if trials:
            entry.update(trials=trials, accepted=accepted)
    if apply and any(count for count, _ in totals.values()):
        with tempfile.NamedTemporaryFile(dir=root, delete=False) as out:
            out.write(provision.encode(roster))
            out.flush()
            os.fsync(out.fileno())
        if path.read_bytes() != raw:
            Path(out.name).unlink()
            raise ValueError("roster changed")
        os.replace(out.name, path)
    return {"roster": roster, "updated": apply and any(count for count, _ in totals.values())}


def _pinned(value):
    if not isinstance(value, str) or not re.fullmatch("[a-f0-9]{64}", value):
        raise ValueError("digest required")
    return value


def _scan(report, scanner):
    fields = {"scanner", "rules_sha256", "manifest_sha256", "status", "findings", "scanned_at"}
    if (not isinstance(report, dict) or set(report) != fields or report["status"] != "completed"
            or report["scanner"] != scanner["id"] or report["rules_sha256"] != scanner["rules_sha256"]
            or type(report["scanned_at"]) is not int or not isinstance(report["findings"], list)):
        raise ValueError("untrusted scan")
    findings = set()
    for item in report["findings"]:
        if not isinstance(item, dict) or set(item) != {"id", "package", "blocking"}:
            raise ValueError("invalid finding")
        if type(item["blocking"]) is not bool or not all(isinstance(item[k], str) and item[k] for k in ("id", "package")):
            raise ValueError("invalid finding")
        version(item["package"])
        findings.add((item["id"], item["package"], item["blocking"]))
    return findings


def dependency_fix(root, profile, requirements, scanner, scan, finding, rescan=None, acceptance=None, audited=None):
    """Propose one approved dependency update and review its rescan. Never releases."""
    def blocked(reason, **extra):
        return {"status": "blocked", "reason": reason, "release": False, **extra}

    try:
        _pinned(scanner["rules_sha256"])
        before = _scan(scan, scanner)
    except (KeyError, TypeError, ValueError):
        return blocked("untrusted_scan")
    if scan["manifest_sha256"] != provision.digest(requirements.encode()):
        return blocked("stale_scan")
    target = [item for item in before if item[0] == finding and item[2]]
    if len(target) != 1:
        return blocked("unknown_finding")
    package = target[0][1]
    name, _ = version(package)
    lines = [line.strip() for line in requirements.splitlines()]
    if package not in lines:
        return blocked("unpinned_dependency")
    try:
        if audited is None:
            cache(root, profile, None, "audit")
        elif audited is not True:
            raise ValueError("unapproved inputs")
        updates(profile, requirements)
        scoped = {"wheels": {pin: sha for pin, sha in profile.get("wheels", {}).items()
                             if re.fullmatch(r"[a-z0-9][a-z0-9._-]*==[0-9]+(?:\.[0-9]+){0,4}", pin)
                             and version(pin)[0] == name}}
        proposal = updates(scoped, requirements)
    except (OSError, ValueError):
        return blocked("unapproved_inputs")
    if len(proposal["updates"]) != 1:
        return blocked("no_approved_fix")
    old, new = requirements.splitlines(), proposal["requirements.txt"].splitlines()
    changed = [(a.strip(), b) for a, b in zip(old, new) if a != b]
    if len(old) != len(new) or changed != [(package, proposal["updates"][0]["to"])]:
        return blocked("unrelated_change")
    candidate = proposal["requirements.txt"]
    pin = provision.digest(candidate.encode())
    result = {"requirements.txt": candidate, "candidate_sha256": pin, "updates": proposal["updates"]}
    if rescan is None:
        return blocked("rescan_required", **result)
    try:
        after = _scan(rescan, scanner)
    except (TypeError, ValueError):
        return blocked("untrusted_rescan", **result)
    if rescan["manifest_sha256"] != pin or rescan["scanned_at"] <= scan["scanned_at"]:
        return blocked("stale_rescan", **result)
    if any(item[0] == finding for item in after):
        return blocked("finding_remains", **result)
    known = {item[0] for item in before if item[2]}
    if any(item[0] not in known for item in after if item[2]):
        return blocked("new_blocking_finding", **result)
    if (not isinstance(acceptance, dict) or acceptance.get("candidate_sha256") != pin
            or acceptance.get("passed") is not True or not isinstance(acceptance.get("reviewer"), str)
            or not acceptance["reviewer"] or acceptance["reviewer"] == scanner["id"]):
        return blocked("acceptance_required", **result)
    reports = [provision.digest(provision.encode(item)) for item in (scan, rescan, acceptance)]
    return {"status": "review_only", "release": False, **result, "evidence": reports,
            "binding_sha256": provision.digest(provision.encode([pin, *reports]))}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("audit", "export", "import", "updates", "rank"))
    parser.add_argument("--home", required=True, type=Path)
    parser.add_argument("--folder", type=Path)
    parser.add_argument("--toolchain", action="store_true")
    parser.add_argument("--sha256")
    parser.add_argument("--apply", action="store_true")
    parser.add_argument("--test-program")
    parser.add_argument("--binary", default="useless")
    args = parser.parse_args()
    try:
        root = provision.safe(args.home, "factory")
        profile = json.loads(provision.safe(root, "runtime.json").read_bytes())
        if args.action == "rank":
            result = rank(root, args.apply)
        elif args.action == "updates":
            cache(root, profile, None, "audit")
            manifest = sys.stdin.read(16385)
            if len(manifest.encode()) > 16384:
                raise ValueError("manifest too large")
            result = updates(profile, manifest)
            if args.test_program and result["updates"]:
                name = args.test_program
                if not pool.valid(name):
                    raise ValueError("invalid program name")
                device = provision.Local(args.home, args.binary)
                info = device.call("factory.negotiate", target=name)
                if (not info["ready"] or info["isolation"] != "container" or list(info["pipelines"]) != [name]
                        or info["pipelines"][name]["build"] != "python"):
                    raise ValueError("require a ready single Python pipeline")
                goal = {"program": name, "goal": "Test approved wheel updates", "isolation": "container",
                        "program_sha256": info["program_sha256"], "deploy": False,
                        "files": {name: {"requirements.txt": result["requirements.txt"]}}}
                job = "deps-" + provision.digest(provision.encode(goal))[:32]
                report = device.call("factory.objective", target=job, text=json.dumps(goal))
                result.update(name=job, status=report["status"], compatible=report["status"] == "completed")
        else:
            if not args.folder and args.action != "audit":
                parser.error("--folder required for cache transfer")
            result = cache(root, profile, args.folder, args.action, args.toolchain, args.sha256)
        print(json.dumps(result))
        return 2 if result.get("compatible") is False else 0
    except (*pool.ERRORS, subprocess.SubprocessError):
        print(json.dumps({"ready": False, "next": "check approved runtime, inputs and operation status"}))
        return 2


if __name__ == "__main__":
    sys.exit(main())
