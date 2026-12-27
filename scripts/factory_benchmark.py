"""Local fixture benchmark. Separate from independent agents, real hosts or model scores."""
import contextlib
import hashlib
import io
import json
import os
from pathlib import Path
import re
import secrets
import subprocess
import sys
import tempfile
import time
from unittest.mock import patch
import zipfile

from language_smoke import arguments, setup, stage, web_service, ROOT
from runtime_conformance import ROUTES

sys.path.insert(0, str(ROOT))
from examples.factory import project, pool, regression, release, submit
from scripts import agent_setup

# Deliberately distinct public regressions and withheld examples.
CASES = {
    "bug": ("print(abs(int(input())))", "print(int(input()))", "-3", "-3", "-67", "-67"),
    "feature": ("print(input())", "print(input().upper())", "abc", "ABC", "two words", "TWO WORDS"),
    "migration": ("print(input())", "import json\nprint(json.loads(input())['value'])",
                  '{"value":9}', "9", '{"other":1,"value":33}', "33"),
    "regression": ("print(input().strip())", "from keep import clean\nprint(clean(input()))",
                   "abc  ", "abc  ", " xyz ", " xyz "),
}


def configure(root, options, aliases):
    root.mkdir()
    binary, factory = setup(root, options, aliases[0])
    cfg = factory / "runtime.json"
    data = {**json.loads(cfg.read_text()), "inline_python": True,
            "repositories": ["local:" + key for key in aliases]}
    if "regression" in aliases:
        artifact = io.BytesIO()
        with zipfile.ZipFile(artifact, "w") as wheel:
            wheel.writestr("keep.py", "def clean(text):\n    return text\n")
            wheel.writestr("keep-1.dist-info/METADATA", "Name: keep\nVersion: 1\n")
            wheel.writestr("keep-1.dist-info/WHEEL", "Tag: py3-none-any\nRoot-Is-Purelib: true\n")
        digest = hashlib.sha256(artifact.getvalue()).hexdigest()
        data["wheels"] = {"keep==1": digest}
        (factory / "wheels").mkdir()
        (factory / "wheels" / (digest + ".whl")).write_bytes(artifact.getvalue())
    cfg.write_text(json.dumps(data))
    subprocess.run([*binary, "enroll"], stdout=subprocess.DEVNULL, check=True,
                   env={**os.environ, "USELESS_AUTH_PASSPHRASE": secrets.token_hex(24)})
    return binary, factory


def enroll(profile, binary, url):
    def connect():
        return agent_setup.execute(type("Args", (), dict(command="connect", profile=profile, url=url,
                                                        evaluation=False, probe=False, from_env=False))())
    ticket = connect()
    match = re.fullmatch("pair approve " + profile +
                         r" --device ([0-9a-f]{64}) --expires-at ([0-9]+) --caller-sha256 ([0-9a-f]{64})",
                         ticket["operator_args"])
    assert match
    subprocess.run([*binary, "pair", "approve", profile, "--device", match[1], "--expires-at", match[2],
                    "--caller-sha256", match[3]], check=True, stdout=subprocess.DEVNULL)
    assert connect()["ready_for_work"]
    return pool.connect(profile, pool.pairing(profile))


def projects(client, root, factory, route):
    for name, (old, new, sample, answer, hidden, expected) in CASES.items():
        start = time.monotonic()
        checkout = root / name
        checkout.mkdir()
        (checkout / "worker.py").write_text(old + "\n")
        tests = regression.generate([{"input": sample, "expect": answer}])
        (checkout / "test_generated.py").write_text(tests["test_generated.py"])
        if name == "regression":
            (checkout / "requirements.txt").write_text("keep==1\n")
        revision = stage(checkout, factory, name)
        request = {"repo": "local:" + name, "revision": revision, "isolation": route}
        prepared = submit.run(client, "inspect-" + name, request, 180)
        assert prepared["tool"] == "factory.prepare"
        if name == "bug":
            assert client.call("factory.status", target="inspect-bug", text=json.dumps(request))["request_matches"]
            try:
                client.call("factory.status", target="inspect-bug", text=json.dumps({**request, "build": "go"}))
            except RuntimeError:
                pass
            else:
                raise AssertionError("unexpected request match")
        assert prepared.get("verified") and prepared["cleanup"] == "clear", prepared
        plan = prepared["preparation"]
        assert plan["builder"] == "python" and plan["ready"]
        if name == "bug":
            before = project.inspect(client, name, {**request, "task": "5", "expect": "5"}, True)
            assert before["status"] == "failed" and before["stage"] == "factory.test", before
            assert before["cleanup"] == "clear" and "output" not in before
            assert before["source_sha256"] == prepared["source_sha256"]
        if name == "regression":
            assert plan["dependencies"] == [{"pin": "keep==1", "state": "restored"}]
        # Only in this isolated fixture does the benchmark own the approval directory.
        doc = plan["pipeline"]
        doc["spec"].update(holdouts=[{"input": hidden, "expect": expected}], minCoveragePercent=100,
                           reproduce=True, resumable=True)
        file = factory / "pipelines" / name / "factory.yaml"
        file.parent.mkdir(parents=True)
        file.write_text(json.dumps(doc))
        request = {"pipeline": name, "goal": "Apply the reviewed " + name + " example",
                   "isolation": route, "files": {"worker.py": new + "\n"}}
        if name == "bug":
            bad = {**request, "files": {"worker.py": "a=int(input())\nif a>0:\n    print(a)\nelse:\n    print(a)\n"}}
            blocked = submit.run(client, "coverage-gate", bad, 240)
            assert blocked.get("error") == "coverage_too_low" and blocked["cleanup"] == "clear", blocked
        report = submit.run(client, "check-" + name, request, 240)
        assert submit.verified_change(report) and report["coverage_percent"] == 100, report
        assert submit.collect_evidence(client, "check-" + name)["files"] == request["files"]
        print("Verified", name, file=sys.stderr, flush=True)
        yield {"scenario": name, "verified": True, "coverage_percent": report["coverage_percent"],
               "cleanup": report["cleanup"], "duration_ms": round((time.monotonic() - start) * 1000)}


def dispatch(root, route, count):
    with contextlib.closing(pool.database(root)) as db:
        for i in range(count):
            job = {"python": "print(6*7)", "expect": "42", "isolation": route}
            pool.enqueue(db, f"burst-{i}", f"project-{i%2}", ["first", "second"], job)
            # A repeated enqueue is idempotent.
            pool.enqueue(db, f"burst-{i}", f"project-{i%2}", ["first", "second"], job)
        health = pool.tick(db)
        assert all(node["ready"] for node in health.values()), health
        # Simulate the controller dying after send but before saving a reply.
        db.execute("UPDATE jobs SET state='sending' WHERE owner IS NOT NULL AND request IS NOT NULL")
    # Restart the controller with only its durable journal.
    with contextlib.closing(pool.database(root)) as db:
        deadline = time.monotonic() + count * 40
        while pool.snapshot(db)["pending"] and time.monotonic() < deadline:
            time.sleep(1)
            pool.tick(db)
        rows = pool.snapshot(db)["jobs"]
        assert len(rows) == count and {r["owner"] for r in rows} == {"first", "second"}, rows
        assert all(r["result"]["verified"] and r["result"]["cleanup"] == "clear" for r in rows), rows
    return {"requests": count, "profiles": 2, "journal_reopened": True, "cleanup": "clear"}


def deliver(root, client, route):
    packet = submit.collect_evidence(client, "check-bug")
    signed = json.loads(packet["manifest"]["payload"])["job"]
    plan = client.call("factory.discover")
    cfg = {"source": "first", "destination": "second",
           "scope_sha256": signed["scope_sha256"], "public_key": plan["provenance_public_key"],
           "workflow_sha256": plan["pipelines"]["bug"]["workflow_sha256"], "pipeline": "bug",
           "source_isolation": route, "isolation": route, "health": {"input": "-2", "expect": "-2"}}
    release.bind(root, "demo", cfg)
    first = packet["patch"]["artifact_sha256"]
    assert release.operate(root, "demo", "promote", "check-bug", first)["healthy"]
    change = {"pipeline": "bug", "goal": "Reuse output", "isolation": route,
              "files": {"worker.py": "value = int(input())\nprint(value)\n"}}
    second = submit.run(client, "revision", change, 240)["artifact_sha256"]
    assert release.operate(root, "demo", "promote", "revision", second)["current"] == second
    assert release.operate(root, "demo", "invoke", probe={"input": "38", "expect": "38"})["healthy"]
    assert release.operate(root, "demo", "rollback")["current"] == first
    assert release.operate(root, "demo", "check")["healthy"]
    return {"promotions": 2, "invoked": True, "rollback": True, "health": "passed"}


def validate(root, options):
    route = ROUTES[options.backend]
    source, factory = configure(root / "first", options, list(CASES))
    dest, _ = configure(root / "second", options, ["demo"])
    client = root / "client"
    client.mkdir()
    with web_service(source) as a, web_service(dest) as b, patch.dict(os.environ, HOME=str(client)):
        first = enroll("first", source, a)
        enroll("second", dest, b)
        controller = pool.private_root()
        result = {"backend": options.backend, "scripted": True, "independent": False, "physical_devices": 0,
                  "pool": dispatch(controller, route, options.burst)}
        print("Verified two profiles and queue recovery", file=sys.stderr, flush=True)
        result["projects"] = list(projects(first, root, factory, route))
        result["delivery"] = deliver(controller, first, route)
        for binary in (source, dest):
            monitor = json.loads(subprocess.check_output([*binary, "do", "factory.monitor"]))
            assert not monitor["environments"] and monitor["analytics"]["cleanup_pending"] == 0
        result["coverage_gate_rejected"] = True
        result["finished_utc"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
        result["original_regression_blocked"] = True
        return result


if __name__ == "__main__":
    parser = arguments()
    parser.add_argument("--burst", type=int, default=6)
    options = parser.parse_args()
    if not __debug__ or not 4 <= options.burst <= 128:
        parser.error("enable assertions and choose a burst size from 4 to 128")
    with tempfile.TemporaryDirectory(prefix="factory-benchmark-") as tmp:
        print(json.dumps(validate(Path(tmp), options)))
