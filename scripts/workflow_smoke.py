#!/usr/bin/env python3
"""A real runtime, a temporary Git repository and scripted, loopback-only A2A and OTLP services."""
import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
import secrets
import sys
from pathlib import Path
import shutil
import subprocess
import tempfile
from threading import Thread

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from examples.factory import submit

FILES = {"worker.py": "from amounts import total\n" + (ROOT / "examples/factory/refunds/worker.py").read_text()
         .replace("def total(items):\n    return sum(amount for amount in items if amount > 0)\n", ""),
         "amounts.py": "def total(items):\n    return sum(items)\n"}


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
    git("add", "worker.py", "test_worker.py")
    git("-c", "user.name=Factory", "-c", "user.email=factory@example.org", "-c", "commit.gpgsign=false",
        "commit", "-qm", "Refund example")
    git("clone", "-q", "--bare", ".", str(bare))
    revision = git("rev-parse", "HEAD").decode().strip()
    factory = home / "factory"
    sources = factory / "sources/refunds"
    sources.mkdir(parents=True)
    (sources / f"{revision}.tar.gz").write_bytes(git("archive", "--format=tar.gz", "--prefix=app/", revision))
    (factory / "runtime.json").write_text(json.dumps({"backend": opts.backend, "image": opts.image,
        "repositories": ["local:refunds"], "gateway": opts.gateway or ("openshell" if opts.backend == "openshell" else "")}))
    probe = call("sandbox.status")
    if probe["status"] != "connected":
        raise RuntimeError(probe)
    print("connected", opts.backend, flush=True)
    pipe = factory / "pipelines/refunds/factory.yaml"
    pipe.parent.mkdir(parents=True)
    yaml = (ROOT / "examples/factory/factory.yaml").read_text().replace("<full lowercase revision>", revision)
    yaml = yaml.replace("backend: docker", "backend: " + opts.backend)
    yaml += "  publish:\n    git: " + json.dumps(str(bare)) + "\n    branch: main\n    callers: [operator]\n"
    pipe.write_text(yaml)
    workflow = {"pipeline": "refunds", "goal": "Include negative refunds in sales totals.", "files": FILES}
    assert "refunds" in call("factory.discover")["pipelines"]
    call("factory.execute", "unapproved", {**workflow, "files": {"test_worker.py": "pass"}}, denied=True)
    (home / "features.json").write_text('{"disabled":["factory-workflows"]}')
    call("factory.execute", "disabled", workflow, denied=True)
    (home / "features.json").write_text("{}")
    report = call("factory.execute", "refund-fix", workflow)
    assert report["status"] == "completed" and report["verified"] and report["cleanup"] == "clear", report
    assert call("factory.execute", "refund-fix", workflow) == report
    assert call("factory.artifacts", "refund-fix", "files") == FILES
    assert len(call("factory.artifacts", "refund-fix", "sbom")["components"]) == 2
    manifest = call("factory.artifacts", "refund-fix")
    assert json.loads(manifest["payload"])["artifact_sha256"] == report["artifact_sha256"]
    call("factory.publish", "refund-fix", "bad", denied=True)
    published = call("factory.publish", "refund-fix", report["artifact_sha256"])
    assert call("factory.publish", "refund-fix", report["artifact_sha256"]) == published
    assert git("--git-dir", str(bare), "rev-parse", "main").decode().strip() == revision
    for path, value in FILES.items():
        assert git("--git-dir", str(bare), "show", published["branch"] + ":" + path).decode() == value
    artifact = factory / "installed/operator/jobs/refund-fix.artifact"
    changed = json.loads(artifact.read_text())
    changed["patch"] += "invalid"
    artifact.write_text(json.dumps(changed))
    call("factory.artifacts", "refund-fix", "patch", denied=True)
    print("verified multi-file patch, provenance, scoped publication and tamper refusal", flush=True)

    calls, logs = [], []
    class Fixture(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_POST(self):
            body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            if self.path == "/v1/logs":
                logs.append(body)
                response = {}
            else:
                assert self.headers.get("Authorization") == "Bearer synthetic"
                prompt = body["params"]["message"]["parts"][0]["text"]
                assert "50 -8" not in prompt and "-7 -3" not in prompt
                calls.append(self.path)
                if self.path == "/planner":
                    answer = {"plan": "Negative sales are ignored. Preserve the negative amounts."}
                elif self.path == "/reviewer":
                    answer = {"approve": True}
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
        for agent in ("planner", "builder", "reviewer"):
            (factory / "agents" / (agent + ".json")).write_text(json.dumps({"url": f"{addr}/{agent}", "authenticated": True}))
            (factory / "agents" / (agent + ".token")).write_text("synthetic")
        (factory / "telemetry.json").write_text(json.dumps({"url": addr + "/v1/logs"}))
        yaml += "  agents: {planner: planner, builder: builder, reviewer: reviewer}\n  events: [alert]\n"
        pipe.write_text(yaml)
        event = {"pipeline": "refunds", "event": "alert", "signal": "Synthetic regression in sales"}
        call("factory.event", "unexpected", {**event, "event": "github_issue"}, denied=True)
        result = call("factory.event", "incident", event)
        assert result["status"] == "completed" and result["cleanup"] == "clear" and result["attempt"] == 2, result
        assert result["telemetry"] == "exported" and len(logs) == 1
        assert not any(x in json.dumps(logs) for x in ["Synthetic regression", "worker.py", "50 -8", "incident"])
        assert calls == ["/planner", "/builder", "/builder", "/reviewer"], calls
        assert any(s["action"] == "holdout" and s["status"] == "failed" for s in result["steps"])
        call("factory.publish", "incident", result["artifact_sha256"], denied=True)
        pipe.write_text(yaml.replace("maxAgentCalls: 4", "maxAgentCalls: 1"))
        limited = call("factory.event", "budget", event)
        assert limited["error"] == "agent_budget_exhausted" and limited["cleanup"] == "clear", limited
        assert calls[4:] == ["/planner"]
        call("factory.artifacts", "budget", denied=True)
        receiver.shutdown()
    assert not call("factory.monitor")["environments"]
    print("verified incident intake, A2A roles, hidden failure, repair, OTLP export and cleanup")

    # Check caller scoping and agent handoff against the real web service.
    pipe.write_text(yaml.split("  agents:")[0])
    (factory / "telemetry.json").unlink()
    enrolled = subprocess.check_output([*binary, "enroll", "builder", "observer"], text=True,
                                       env={**os.environ, "USELESS_AUTH_PASSPHRASE": secrets.token_hex(24)})
    tokens = dict(line.split(":", 1) for line in enrolled.splitlines() if line.startswith(("builder:", "observer:")))
    server = subprocess.Popen([*binary, "web", "--listen", "127.0.0.1:0"], stdout=subprocess.PIPE, text=True)
    try:
        origin = server.stdout.readline().strip().removeprefix("web ")
        builder = submit.Device(origin, tokens["builder"])
        observer = submit.Device(origin, tokens["observer"])
        pipeline = builder.call("factory.discover")["pipelines"]["refunds"]
        assert not pipeline["publish"] and "holdouts" not in pipeline
        result = submit.run(builder, "paired", workflow, 120)
        assert result["verified"] and result["cleanup"] == "clear", result
        assert builder.call("factory.artifacts", target="paired", text="files") == FILES
        for client, method, value in [(observer, "factory.artifacts", "files"),
                                      (builder, "factory.publish", result["artifact_sha256"])]:
            try:
                client.call(method, target="paired", text=value)
            except RuntimeError:
                continue
            raise AssertionError(f"unauthorized access to {method}")
        print("verified authenticated A2C workflow, scoped artifacts and publication denial")
    finally:
        server.terminate()
        server.wait(timeout=10)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=ROOT / "target/debug/useless")
    parser.add_argument("--backend", choices=("docker", "openshell", "kata"), default="docker")
    parser.add_argument("--image", required=True)
    parser.add_argument("--gateway")
    with tempfile.TemporaryDirectory(prefix="useless-pipeline-") as tmp:
        check(Path(tmp), parser.parse_args())
