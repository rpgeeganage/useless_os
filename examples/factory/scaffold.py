"""Create a starter or draft owner files from a successful factory.prepare report."""
import argparse
import json
from pathlib import Path
import re
import sys

from . import pool, project

KINDS = ("api", "web", "worker", "scheduled")
HEADER = """import json
import sys

value = json.load(sys.stdin)
"""
SERVICE = """req, state = value["request"], value["state"]
writing = req["method"] == "POST"
"""
COUNTER = """if writing:
    if type(req["body"]) is not int:
        raise ValueError("expected an integer")
    state["total"] += req["body"]
response = state
"""
PAGE = """from html import escape

if writing:
    title = req["body"]
    if not isinstance(title, str) or len(title) > 128:
        raise ValueError("expected a short title")
    state["title"] = title
response = {"html": "<main><h1>" + escape(state["title"]) + "</h1></main>"}
"""
REPLY = """reply = {"response": response}
if writing:
    reply["state"] = state
print(json.dumps(reply))
"""


def example(kind, name):
    if not pool.valid(name) or kind not in KINDS:
        raise ValueError("invalid starter or program name")
    service, timer = None, None
    if kind in ("api", "web"):
        api = kind == "api"
        code = HEADER + SERVICE + (COUNTER if api else PAGE) + REPLY
        path = "/total" if api else "/page"
        field, default = ("total", 0) if api else ("title", "Welcome")
        get = {"method": "GET", "path": path, "key": "sample"}
        post = dict(get, method="POST", body=7 if api else "<News>")
        content = {"total": 0} if api else {"html": "<main><h1>Welcome</h1></main>"}
        service = {"routes": [{"method": m, "path": path, "pipeline": name} for m in ("GET", "POST")],
                   "health": {"request": get, "expect": content}, "backupSlots": 2,
                   "migrations": [{"field": field, "default": default}]}
        cases = [({"request": get, "state": {field: default}}, {"response": content}),
                 ({"request": post, "state": {field: default}},
                  {"response": {"total": 7} if api else {"html": "<main><h1>&lt;News&gt;</h1></main>"},
                   "state": {field: post["body"]}})]
        request = {"op": "request", "api": post}
    elif kind == "worker":
        code = HEADER + 'print(json.dumps({"unique": sorted(set(value))}))\n'
        cases = [(["b", "a", "a"], {"unique": ["a", "b"]}), ([], {"unique": []})]
        request = {"op": "invoke", "pipeline": name, "input": '["b","b","a"]'}
    else:
        code = HEADER + 'print(json.dumps({"count": len(value), "sum": sum(value)}))\n'
        cases = [([], {"count": 0, "sum": 0}), ([4, -1, 5], {"count": 3, "sum": 8})]
        timer = {"kind": "invoke", "run": {"input": "[5, 9]", "expect": '{"count": 2, "sum": 14}'}}
        request = {"op": "invoke", "pipeline": name, **timer["run"]}
    probes = [{"input": json.dumps(v), "expect": json.dumps(r)} for v, r in cases]
    return code, probes, service, timer, dict(request, program=name)


def put(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("x", encoding="utf-8") as output:
        output.write(json.dumps(value, indent=2) + "\n")


def create(out, kind, name):
    code, probes, service, _, request = example(kind, name)
    out.mkdir(mode=0o700)
    folder = out / "project"
    folder.mkdir()
    (folder / "worker.py").write_text("print(0)\n")
    (folder / "requirements.txt").write_text("")
    (folder / "test_worker.py").write_text(
        "import subprocess, sys, unittest\n\nclass TestWorker(unittest.TestCase):\n"
        "    def test_response(self):\n"
        f"        result = subprocess.check_output([sys.executable, 'worker.py'], input={probes[0]['input']!r}, text=True)\n"
        f"        self.assertEqual(result.strip(), {probes[0]['expect']!r})\n")
    put(out / "proposal.json", {"program": name, "goal": "Implement the " + kind + " contract",
                                "deploy": True, "files": {name: {"worker.py": code}}})
    put(out / "request.json", request)
    if service:
        put(out / "start.json", {"program": name, "op": "service-start"})
    return {"project": str(folder), "next": "factory.prepare", "proposal": str(out / "proposal.json")}


def draft(out, name, report, digest, kind=None, checks=None):
    if not pool.valid(name) or not re.fullmatch("[a-f0-9]{64}", digest) or not project.passed(report):
        raise ValueError("require a verified preparation, program name and independent archive digest")
    plan = report["preparation"]
    source = plan["source"]
    isolation = plan["onboarding"]["isolation"]
    if (not plan["ready"] or plan["blocked"] or digest != source["archive_sha256"]
            or report.get("isolation") != isolation or source["backend"] != pool.submit.ISOLATION.get(isolation)
            or digest != report["source_sha256"] or digest != plan["source_sha256"]
            or source["backend"] != report["backend"] or source["build"] != plan["builder"]
            or isolation not in ("container", "gateway", "microvm", "gvisor")):
        raise ValueError("prepared source or isolation mismatch")
    # Rebuild the permitted shape. Never copy workflow commands or policy from source.
    template = {"editable": plan["editable"], "pinnedFiles": plan["inventory"]["sources"]}
    program = {"isolation": isolation, "pipelines": [name], "continuous": True}
    if kind:
        if plan["builder"] != "python" or plan["editable"] != ["worker.py"]:
            raise ValueError("starter requires the Python worker contract")
        _, probes, service, timer, _ = example(kind, name)
        if service:
            program["service"] = service
        if timer:
            program.update(intervalSeconds=3600, maintenance=[timer, {"kind": "prune"}],
                           limits={"snapshotRetentionDays": 7})
    else:
        probes = checks
    if (not isinstance(probes, list) or not 1 <= len(probes) <= 12
            or any(not isinstance(p, dict) or set(p) != {"input", "expect"}
                   or any(not isinstance(v, str) or len(v.encode()) > 8192 for v in p.values()) for p in probes)):
        raise ValueError("supply independent input and expect strings")
    program["health"] = {name: probes[0]}
    recipe = {"source": source, "template": name, "holdouts": probes}
    if any(len(json.dumps(v, indent=2)) >= 65536 for v in (recipe, template, program)):
        raise ValueError("owner configuration too large")
    out.mkdir(mode=0o700)
    put(out / "templates" / (name + ".json"), template)
    put(out / "pipelines" / name / "recipe.json", recipe)
    put(out / "programs" / (name + ".json"), program)
    return {"draft": str(out), "approval_required": True, "next": "review_owner_files"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    new = commands.add_parser("create")
    new.add_argument("kind", choices=KINDS)
    bind = commands.add_parser("draft")
    group = bind.add_mutually_exclusive_group(required=True)
    group.add_argument("--kind", choices=KINDS)
    group.add_argument("--checks", type=Path)
    bind.add_argument("--sha256", required=True)
    for sub in (new, bind):
        sub.add_argument("name")
        sub.add_argument("out", type=Path)
    args = parser.parse_args()
    try:
        if args.command == "create":
            result = create(args.out, args.kind, args.name)
        else:
            result = draft(args.out, args.name, json.load(sys.stdin), args.sha256, args.kind,
                           json.loads(args.checks.read_text()) if args.checks else None)
    except pool.ERRORS as exc:
        print(json.dumps({"error": str(exc)}))
        return 2
    print(json.dumps(result))
    return 0


if __name__ == "__main__":
    sys.exit(main())
