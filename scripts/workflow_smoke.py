#!/usr/bin/env python3
"""A real runtime, a temporary Git repository and scripted, loopback-only A2A and OTLP services."""
import argparse
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import io
import json
import os
import secrets
import sys
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
from threading import Thread
import zipfile

from language_smoke import web_service

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from examples.factory import isolation, submit

FILES = {"worker.py": "from amounts import total\n" + (ROOT / "examples/factory/refunds/worker.py").read_text()
         .replace("def total(items):\n    return sum(amount for amount in items if amount > 0)\n", ""),
         "amounts.py": "def total(items):\n    return sum(items)\n"}


def stage_dependency(checkout, factory):
    """Supply the exact sample dependency used to check the offline workflow's SBOM."""
    pin = "example==1.2.3"
    (checkout / "requirements.txt").write_text(pin + "\n")
    data = io.BytesIO()
    with zipfile.ZipFile(data, "w") as wheel:
        wheel.writestr(zipfile.ZipInfo("example.py"), '__version__ = "1.2.3"\n')
        info = "example-1.2.3.dist-info/"
        wheel.writestr(zipfile.ZipInfo(info + "METADATA"), "Name: example\nVersion: 1.2.3\n")
        wheel.writestr(zipfile.ZipInfo(info + "WHEEL"), "Root-Is-Purelib: true\nTag: py3-none-any\n")
    digest = hashlib.sha256(data.getvalue()).hexdigest()
    wheels = factory / "wheels"
    wheels.mkdir(parents=True)
    (wheels / (digest + ".whl")).write_bytes(data.getvalue())
    return {pin: digest}


def check(root, opts):
    home, trusted = root / "home", root / "trusted"
    binary = [str(opts.binary.resolve()), "--home", str(home)]
    shutil.copytree(ROOT / "trusted", trusted)
    subprocess.check_output([*binary, "--trusted", str(trusted), "init"])
    subprocess.check_output([*binary, "boot"])

    def call(action, target=None, text=None, denied=False):
        cmd = [*binary, "do", action]
        if target:
            cmd.append(target)
        if text is not None:
            cmd.extend(["--text", text if isinstance(text, str) else json.dumps(text)])
        result = subprocess.run(cmd, capture_output=True, text=True, timeout=630)
        if denied:
            assert result.returncode, action
            return
        if result.returncode:
            raise RuntimeError(result.stderr + result.stdout)
        return json.loads(result.stdout)

    checkout = root / "checkout"
    bare = root / "project.git"
    shutil.copytree(ROOT / "examples/factory/refunds", checkout)
    def git(*args):
        return subprocess.check_output(["git", *args], cwd=checkout, stderr=subprocess.PIPE)
    git("init", "-qb", "main")
    (checkout / "deprecated.txt").write_text("retire me")
    (checkout / "old.txt").write_text("move this\n")
    (checkout / "old.txt").chmod(0o755)
    factory = home / "factory"
    wheels = stage_dependency(checkout, factory)
    git("add", "worker.py", "test_worker.py", "old.txt", "deprecated.txt", "requirements.txt")
    git("-c", "user.name=Factory", "-c", "user.email=factory@example.org", "-c", "commit.gpgsign=false",
        "commit", "-qm", "Refund example")
    git("clone", "-q", "--bare", ".", str(bare))
    revision = git("rev-parse", "HEAD").decode().strip()
    sources = factory / "sources/refunds"
    sources.mkdir(parents=True)
    (sources / f"{revision}.tar.gz").write_bytes(git("archive", "--format=tar.gz", "--prefix=app/", revision))
    (factory / "runtime.json").write_text(json.dumps({"backend": opts.backend, "image": opts.image,
        "repositories": ["local:refunds"], "wheels": wheels,
        "gateway": opts.gateway or ("openshell" if opts.backend == "openshell" else "")}))
    probe = call("sandbox.status")
    if probe["status"] != "connected":
        raise RuntimeError(probe)
    print("connected", opts.backend, flush=True)
    pipe = factory / "pipelines/refunds/factory.yaml"
    pipe.parent.mkdir(parents=True)
    yaml = (ROOT / "examples/factory/factory.yaml").read_text().replace("<full lowercase revision>", revision)
    yaml = yaml.replace("backend: docker", "backend: " + opts.backend)
    yaml += "  resumable: true\n  costPerCallMicros: 1200\n  publish:\n    git: " + json.dumps(str(bare)) + "\n    branch: main\n    callers: [operator]\n"
    yaml = yaml.replace("amounts.py]", "amounts.py, old.txt, new.txt, deprecated.txt]")
    pipe.write_text(yaml)
    workflow = {"pipeline": "refunds", "goal": "Include negative refunds in sales totals.", "files": FILES}
    catalog = call("factory.discover")
    assert "refunds" in catalog["pipelines"]
    assert catalog["provenance_public_key"] is None
    assert catalog["task_skills"]["evidence"] == "inspect-patch"
    assert catalog["task_skills"]["observability"] == "diagnose-factory"
    call("factory.execute", "unapproved", {**workflow, "files": {"test_worker.py": "pass"}}, denied=True)
    (home / "features.json").write_text('{"disabled":["factory-workflows"]}')
    call("factory.execute", "disabled", workflow, denied=True)
    (home / "features.json").write_text("{}")
    workflow = {**workflow, "files": {**FILES, "deprecated.txt": None}, "renames": {"old.txt": "new.txt"}}
    for name, bad in [("illegal-move", {"test_worker.py": "new.txt"}), ("collision", {"old.txt": "amounts.py"})]:
        call("factory.execute", name, {**workflow, "renames": bad}, denied=True)
    report = call("factory.execute", "refund-fix", workflow)
    assert report["status"] == "completed" and report["verified"] and report["cleanup"] == "clear", report
    assert call("factory.execute", "refund-fix", workflow) == report
    assert call("factory.artifacts", "refund-fix", "files") == {**FILES, "old.txt": None, "new.txt": "move this\n", "deprecated.txt": None}
    sbom = call("factory.artifacts", "refund-fix", "sbom")
    assert sbom["metadata"]["component"]["hashes"][0]["content"] == report["worker_sha256"]
    assert any(c["name"] == "example" and c["version"] == "1.2.3" for c in sbom["components"])
    manifest = call("factory.artifacts", "refund-fix")
    assert json.loads(manifest["payload"])["artifact_sha256"] == report["artifact_sha256"]
    # Pin on the disposable device's local channel, before requesting paired evidence.
    public_key = call("factory.discover")["provenance_public_key"]
    assert public_key == manifest["public_key"]
    call("factory.publish", "refund-fix", "bad", denied=True)
    published = call("factory.publish", "refund-fix", report["artifact_sha256"])
    assert call("factory.publish", "refund-fix", report["artifact_sha256"]) == published
    assert git("--git-dir", str(bare), "rev-parse", "main").decode().strip() == revision
    for path, value in FILES.items():
        assert git("--git-dir", str(bare), "show", published["branch"] + ":" + path).decode() == value
    tree = git("--git-dir", str(bare), "ls-tree", published["branch"]).decode()
    assert "old.txt" not in tree and "deprecated.txt" not in tree
    assert any(line.startswith("100755") and line.endswith("new.txt") for line in tree.splitlines())
    workflow = {"pipeline": "refunds", "goal": workflow["goal"], "files": FILES}
    artifact = factory / "installed/operator/jobs/refund-fix.artifact"
    changed = json.loads(artifact.read_text())
    changed["patch"] += "invalid"
    artifact.write_text(json.dumps(changed))
    call("factory.artifacts", "refund-fix", "patch", denied=True)
    print("verified multi-file patch, provenance, scoped publication and tamper refusal", flush=True)

    # Interrupt our own CLI during verification, then recover from disk.
    with subprocess.Popen([*binary, "do", "factory.execute", "restore", "--text", json.dumps(workflow)],
                          stdout=subprocess.DEVNULL) as worker:
        record = factory / "installed/operator/jobs/restore.json"
        end = time.monotonic() + 180
        try:
            while worker.poll() is None and time.monotonic() < end:
                if record.exists():
                    state = json.loads(record.read_text())
                    if "candidate" in state and state["report"]["stage"] in ("prepare", "test", "build"):
                        break
                time.sleep(0.02)
            else:
                raise RuntimeError("no candidate checkpoint")
        finally:
            worker.terminate()
    interrupted = call("factory.status", "restore")
    assert interrupted["status"] == "interrupted" and interrupted["resumable"]
    assert "candidate" not in interrupted
    pipe.write_text(yaml + "# updated policy\n")
    call("factory.resume", "restore", denied=True)
    pipe.write_text(yaml)
    restored = call("factory.resume", "restore")
    assert restored["verified"] and restored["resume_count"] == 1 and restored["cleanup"] == "clear", restored
    assert "candidate" not in json.loads(record.read_text())
    call("factory.resume", "restore", denied=True)
    print("recovered interrupted verification without resetting the budget", flush=True)
    calls, logs, metrics, traces = [], [], [], []
    class Fixture(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_POST(self):
            body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            if self.path == "/v1/metrics":
                metrics.append(body)
                if len(metrics) == 1:
                    self.send_response(503)
                    self.end_headers()
                    return
                response = {"partialSuccess": {}}
            elif self.path == "/v1/traces":
                traces.append(body)
                response = {}
            elif self.path == "/v1/logs":
                logs.append(body)
                response = {}
            else:
                assert self.headers.get("Authorization") == "Bearer synthetic"
                prompt = body["params"]["message"]["parts"][0]["text"]
                assert "50 -8" not in prompt and "-7 -3" not in prompt
                calls.append(self.path)
                if self.path == "/planner":
                    answer = {"plan": "Negative sales are ignored. Preserve the negative amounts."}
                elif self.path in ("/reviewer", "/audit"):
                    answer = {"approve": self.path == "/reviewer"}
                else:
                    candidate = dict(FILES)
                    if calls.count("/builder") == 1:
                        candidate["amounts.py"] = "def total(items):\n    return sum(abs(x) for x in items)\n"
                    answer = {"files": candidate}
                task = {"status": {"state": "TASK_STATE_COMPLETED"}, "artifacts": [{"parts": [{"text": json.dumps(answer)}]}]}
                response = {"id": body["id"], "jsonrpc": "2.0", "result": {"task": task}}
            self.send_response(200)
            self.end_headers()
            self.wfile.write(json.dumps(response).encode())

    with ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as receiver:
        Thread(target=receiver.serve_forever, daemon=True).start()
        addr = f"http://127.0.0.1:{receiver.server_port}"
        (factory / "agents").mkdir()
        for agent in ("planner", "builder", "reviewer", "audit"):
            (factory / "agents" / (agent + ".json")).write_text(json.dumps({"url": f"{addr}/{agent}", "authenticated": True}))
            (factory / "agents" / (agent + ".token")).write_text("synthetic")
        (factory / "telemetry.json").write_text(json.dumps({"url": addr + "/v1/logs", "extended": True}))
        yaml += "  agents: {planner: planner, builder: builder, reviewer: reviewer}\n  events: [alert]\n"
        pipe.write_text(yaml)
        event = {"pipeline": "refunds", "event": "alert", "signal": "Synthetic regression in sales"}
        call("factory.event", "unexpected", {**event, "event": "github_issue"}, denied=True)
        result = call("factory.event", "incident", event)
        assert result["status"] == "completed" and result["cleanup"] == "clear" and result["attempt"] == 2, result
        assert result["estimated_cost_micros"] == 4800
        assert result["telemetry"] == "queued" and len(logs) == len(metrics) == 1 and not traces
        assert call("factory.monitor")["telemetry_pending"] == 1
        # A different process with the same device state retries only the failed signals.
        with web_service(binary):
            for _ in range(25):
                time.sleep(1)
                if call("factory.status", "incident").get("telemetry") == "exported":
                    break
            else:
                raise RuntimeError("OTLP did not recover")
        assert call("factory.monitor")["telemetry_pending"] == 0
        assert len(logs) == len(traces) == 1 and len(metrics) == 2 and metrics[0] == metrics[1]
        assert not any(x in json.dumps([logs, metrics, traces]) for x in ["Synthetic regression", "worker.py", "50 -8", "incident"])
        assert calls == ["/planner", "/builder", "/builder", "/reviewer"], calls
        assert any(s["action"] == "holdout" and s["status"] == "failed" for s in result["steps"])
        call("factory.publish", "incident", result["artifact_sha256"], denied=True)
        pipe.write_text(yaml.replace("maxAgentCalls: 4", "maxAgentCalls: 1"))
        limited = call("factory.event", "budget", event)
        assert limited["error"] == "agent_budget_exhausted" and limited["cleanup"] == "clear", limited
        assert calls[4:] == ["/planner"]
        call("factory.artifacts", "budget", denied=True)
        pipe.write_text(yaml.replace("reviewer: reviewer", "reviewer: reviewer, secondReviewer: audit")
                         .replace("maxAttempts: 2", "maxAttempts: 1"))
        disputed = call("factory.execute", "conflict", workflow)
        assert disputed["error"] == "review_failed" and disputed["review_votes"] == [True, False], disputed
        assert disputed["cleanup"] == "clear"
        call("factory.artifacts", "conflict", denied=True)
        receiver.shutdown()
    assert not call("factory.monitor")["environments"]
    print("verified incident intake, A2A roles, hidden failure, repair, OTLP export and cleanup")

    # Check caller scoping and agent handoff against the real web service.
    pipe.write_text(yaml.split("  agents:")[0])
    (factory / "telemetry.json").unlink()
    cfg = factory / "runtime.json"
    cfg.write_text(json.dumps({**json.loads(cfg.read_text()), "inline_python": True}))
    enrolled = subprocess.check_output([*binary, "enroll", "builder", "observer"], text=True,
                                       env={**os.environ, "USELESS_AUTH_PASSPHRASE": secrets.token_hex(24)})
    tokens = dict(line.split(":", 1) for line in enrolled.splitlines() if line.startswith(("builder:", "observer:")))
    with web_service(binary) as origin:
        builder = submit.Device(origin, tokens["builder"])
        observer = submit.Device(origin, tokens["observer"])
        pipeline = builder.call("factory.discover")["pipelines"]["refunds"]
        assert not pipeline["publish"] and "holdouts" not in pipeline
        info = submit.preflight(builder)
        route = info["pipelines"]["refunds"]
        assert not route["change_blockers"] and not route["draft_eligible"], info
        assert "github_source_required" in route["issue_blockers"]
        route = {"docker": "container", "gvisor": "gvisor", "kata": "microvm", "openshell": "gateway"}[opts.backend]
        probe = isolation.check(builder, route)
        assert len(probe["jobs"]) == 2 and probe["backend"] == opts.backend
        check = builder.call("factory.onboard", target="repair",
                             text=json.dumps({"pipeline": "refunds", "isolation": route}))
        assert check["ready"] and check["backend"] == opts.backend, check
        result = submit.run(builder, "paired", {**workflow, "isolation": route}, 120)
        assert result["isolation"] == route and result["backend"] == opts.backend, result
        assert result["verified"] and result["cleanup"] == "clear", result
        packet = submit.collect_evidence(builder, "paired")
        assert packet["files"] == FILES
        assert submit.summary(result)["verified"] and "output" not in submit.summary(result)
        if opts.verifier:
            def verify(job, key):
                return subprocess.run([str(opts.verifier.resolve()), job, key], input=json.dumps(packet),
                                      text=True, capture_output=True, timeout=15)
            receipt = verify("paired", public_key)
            assert receipt.returncode == 0, receipt.stderr
            verified = json.loads(receipt.stdout)
            assert verified["backend"] == opts.backend and verified["isolation"] == route
            assert json.loads(receipt.stdout)["artifact_sha256"] == result["artifact_sha256"]
            assert verify("different", public_key).returncode and verify("paired", "01" * 32).returncode
            for part, field in [("manifest", "payload"), ("sbom", "version"), ("files", "worker.py"), ("patch", "patch")]:
                old, packet[part][field] = packet[part][field], "tampered"
                assert verify("paired", public_key).returncode
                packet[part][field] = old
            print("verified signed paired evidence, rejected altered evidence and mismatched identities")
        for client, method, value in [(observer, "factory.artifacts", "files"),
                                      (builder, "factory.publish", result["artifact_sha256"])]:
            try:
                client.call(method, target="paired", text=value)
            except RuntimeError:
                continue
            raise AssertionError(f"unauthorized access to {method}")
        print("verified authenticated A2C workflow, scoped artifacts and publication denial")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=ROOT / "target/debug/useless")
    parser.add_argument("--backend", choices=("docker", "openshell", "kata", "gvisor"), default="docker")
    parser.add_argument("--image", required=True)
    parser.add_argument("--gateway")
    parser.add_argument("--verifier", type=Path, help="also check paired evidence using the built verify_factory example")
    with tempfile.TemporaryDirectory(prefix="useless-pipeline-") as tmp:
        check(Path(tmp), parser.parse_args())
