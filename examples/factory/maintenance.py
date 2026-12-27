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
