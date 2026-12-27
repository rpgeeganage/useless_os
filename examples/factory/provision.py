"""Provision one program from a device-owned intake rule. Run as the provisioning agent."""
import argparse
import gzip
import hashlib
import io
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tarfile
import tempfile

from . import pool, scaffold, submit

ENVIRONMENTS = ("development", "testing", "staging", "production")
CONTRACTS = {"api": r"\b(counter|inventory count|running total)\b",
             "web": r"\b(title page|web page|webpage)\b",
             "scheduled": r"\b(scheduled|periodic) (sum|totals?|batch)\b",
             "worker": r"\b(unique|deduplicate|deduplication)\b"}


def select(goal):
    if not isinstance(goal, str) or not 1 <= len(goal.strip().encode()) <= 4096:
        raise ValueError("supply an objective")
    matches = [kind for kind, pattern in CONTRACTS.items() if re.search(pattern, goal.lower())]
    if len(matches) != 1:
        raise ValueError("choose one supported requirement or use an approved repository with a builder")
    return matches[0]


def digest(data):
    return hashlib.sha256(data).hexdigest()


def encode(value):
    return (json.dumps(value, sort_keys=True, indent=2) + "\n").encode()


def safe(root, relative):
    path = root
    if Path(relative).is_absolute() or ".." in Path(relative).parts:
        raise ValueError("invalid device path")
    for part in Path(relative).parts:
        path = path / part
        if path.is_symlink():
            raise ValueError("symlink in device configuration")
    return path


def install(root, entries):
    """Stage without replacing any different approval. Publish the program last."""
    checked = []
    for relative, data in entries.items():
        path = safe(root, relative)
        if path.exists():
            if path.read_bytes() != data:
                raise ValueError("existing definition differs, use the approved upgrade path")
        else:
            checked.append((path, data))
    for path, data in checked:
        path.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
        with tempfile.NamedTemporaryFile(dir=path.parent) as tmp:
            tmp.write(data)
            tmp.flush()
            os.fsync(tmp.fileno())
            os.link(tmp.name, path)


def archive(tree):
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w") as tar:
        for path in sorted(tree.iterdir()):
            data = path.read_bytes()
            item = tarfile.TarInfo("app/" + path.name)
            item.size = len(data)
            tar.addfile(item, io.BytesIO(data))
    return gzip.compress(buffer.getvalue(), mtime=0)


class Local:
    def __init__(self, home, binary):
        self.command = [str(binary), "--home", str(home)]

    def call(self, tool, target=None, text=None):
        cmd = [*self.command, "do", tool]
        if target:
            cmd.append(target)
        if text:
            cmd.extend(["--text", text])
        result = subprocess.run(cmd, capture_output=True, timeout=3600)
        if result.returncode:
            raise RuntimeError("device rejected " + tool + ", inspect the original operation")
        return json.loads(result.stdout)


def intake(device, root, name, request):
    if not pool.valid(name) or not isinstance(request, dict) or set(request) - {"objective", "environment"}:
        raise ValueError("expected objective and an approved environment")
    rule = json.loads(safe(root, f"intake/{name}.json").read_bytes())
    env, goal = request["environment"], request["objective"]
    if (not isinstance(rule, dict) or env not in ENVIRONMENTS or rule.get("environment") != env
            or rule.get("isolation") not in set(submit.ISOLATION) - {"managed"}
            or not isinstance(goal, str) or not 1 <= len(goal.strip().encode()) <= 4096):
        raise ValueError("intake rule mismatch")
    if safe(root, f"pipelines/{name}/factory.yaml").exists():
        raise ValueError("pipeline already has a workflow")
    with tempfile.TemporaryDirectory() as folder:
        stage = Path(folder)
        kind = None
        if "source" in rule:
            source = rule["source"]
            pin = source["archive_sha256"]
            query = {k: source[k] for k in ("repo", "revision", "build", "subdir") if k in source}
            if not re.fullmatch("[a-f0-9]{64}", pin):
                raise ValueError("approved source digest required")
        else:
            kind = select(goal)
            if rule["starter"] != kind:
                raise ValueError("starter outside approval")
            scaffold.create(stage / "kit", kind, name)
            data = archive(stage / "kit/project")
            pin = digest(data)
            # Local generated sources use a content revision and a separate full archive pin.
            install(root, {f"sources/{name}/{pin[:40]}.tar.gz": data})
            query = {"repo": "local:" + name, "revision": pin[:40], "build": "python"}
        query["isolation"] = rule["isolation"]
        operation = "prepare-" + digest(encode([query, name, pin]))[:32]
        report = device.call("factory.prepare", target=operation, text=json.dumps(query))
        if report.get("name") != operation:
            raise RuntimeError("unexpected preparation")
        if report.get("status") != "completed":
            return {"ready": False, "job": operation, "status": report.get("status"), "next": "factory.status"}
        if any(report["preparation"]["source"].get(k, "") != v for k, v in query.items() if k != "isolation"):
            raise RuntimeError("prepared source changed")
        draft = stage / "definitions"
        scaffold.draft(draft, name, report, pin, kind=kind, checks=rule.get("checks"))
        template = json.loads((draft / f"templates/{name}.json").read_bytes())
        if not kind and set(template["editable"]) != set(rule["editable"]):
            raise ValueError("editable paths differ from approval")
        for key in ("agents", "maxAgentCalls", "costPerCallMicros", "resumable", "useMemory"):
            if key in rule:
                template[key] = rule[key]
        program = json.loads((draft / f"programs/{name}.json").read_bytes())
        program["environment"] = env
        for key in ("limits", "probeSeconds", "repair"):
            if key in rule:
                program[key] = rule[key]
        if "storage" in rule or "recoverySeconds" in rule or "allowRestore" in rule:
            service = program["service"]
            service["storage"] = rule.get("storage", {"backend": "sqlite"})
            service["allowRestore"] = rule.get("allowRestore", False)
            if "recoverySeconds" in rule:
                program.update(intervalSeconds=rule["recoverySeconds"], maintenance=[{"kind": "recovery", "slot": 1}])
        recipe = f"pipelines/{name}/recipe.json"
        install(root, {f"templates/{name}.json": encode(template), recipe: (draft / recipe).read_bytes(),
                       f"programs/{name}.json": encode(program)})
        info = device.call("factory.negotiate", target=name)
        if info.get("environment") != env or info["isolation"] != rule["isolation"]:
            raise RuntimeError("installed program changed")
        return {"ready": info["ready"] and info["storage_ready"], "blocked": info["blocked"],
                "program": name, "environment": env, "program_sha256": info["program_sha256"],
                "starter": kind, "storage_ready": info["storage_ready"], "next": "factory.negotiate"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("program")
    parser.add_argument("--home", type=Path, required=True)
    parser.add_argument("--binary", default="useless")
    args = parser.parse_args()
    try:
        root = safe(args.home, "factory")
        with pool.locked(root, "intake.lock"):
            result = intake(Local(args.home, args.binary), root, args.program, json.load(sys.stdin))
        print(json.dumps(result))
        return 0 if result["ready"] else 2
    except (*pool.ERRORS, subprocess.SubprocessError):
        print(json.dumps({"ready": False, "next": "check device intake policy, preparation and program identity"}))
        return 2


if __name__ == "__main__":
    sys.exit(main())
