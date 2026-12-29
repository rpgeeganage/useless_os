"""Offline, disposable end-to-end tests for program delivery and recovery."""
from datetime import datetime, timezone
import hashlib
import http.client
import json
import os
from pathlib import Path
import secrets
import shutil
import subprocess
import sys
import tempfile
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from threading import Thread

from language_smoke import ROOT, arguments, setup, stage, web_service

sys.path.insert(0, str(ROOT))
from examples.factory import submit, program as client


def put(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(data, indent=2) + "\n")


def check(root, options):
    binary, factory = setup(root, options, "projects")
    route = dict(docker="container", openshell="gateway", kata="microvm", gvisor="gvisor")[options.backend]

    def call(action, name=None, text=None, denied=False):
        cmd = [*binary, "do", action]
        if name:
            cmd.append(name)
        if text is not None:
            cmd.extend(["--text", text if isinstance(text, str) else json.dumps(text)])
        result = subprocess.run(cmd, capture_output=True, timeout=720, text=True)
        if denied:
            assert result.returncode != 0, result.stdout
            return
        if result.returncode:
            raise RuntimeError(result.stderr + result.stdout)
        return json.loads(result.stdout)

    src = root / "projects"
    shutil.copytree(ROOT / "examples/factory/projects", src, ignore=shutil.ignore_patterns("target", "node_modules"))
    shutil.copytree(ROOT / "examples/factory/worker", src / "log", ignore=shutil.ignore_patterns("__pycache__"))
    (src / "python").mkdir()
    (src / "python/worker.py").write_text("print(0)\n")
    (src / "python/test_worker.py").write_text("import unittest\nclass Test(unittest.TestCase):\n def test_ok(self): self.assertTrue(True)\n")
    revision = stage(src, factory, "projects")
    archive = factory / f"sources/projects/{revision}.tar.gz"
    source = {"repo": "local:projects", "revision": revision, "backend": options.backend,
              "archive_sha256": hashlib.sha256(archive.read_bytes()).hexdigest()}
    # Separately pinned repository for the downstream integration test.
    downstream = root / "downstream"
    shutil.copytree(src / "node", downstream / "node")
    revision2 = stage(downstream, factory, "downstream")
    downstream_archive = factory / f"sources/downstream/{revision2}.tar.gz"
    second_source = {**source, "repo": "local:downstream", "revision": revision2,
                     "archive_sha256": hashlib.sha256(downstream_archive.read_bytes()).hexdigest()}
    cfg = json.loads((factory / "runtime.json").read_text())
    cfg["repositories"].append("local:downstream")
    put(factory / "runtime.json", cfg)
    programs = factory / "programs"
    directory = factory / "installed/operator"

    def pipeline(name, lang, **opts):
        log = lang == "make" or name=="python"
        case = {"input": "FAIL: test_total\n", "expect": json.dumps({"tests_run": None, "failures": ["test_total"]})} if log else {"input": "50 -8", "expect": "42"}
        template = {"editable": ["proof.txt"], "useMemory": True, **opts}
        put(factory / f"templates/{name}.json", template)
        put(factory / f"pipelines/{name}/recipe.json", {"template": name,
            "source": {**(second_source if name=="right" else source), "build": lang, "subdir": "log" if log else lang}, "holdouts": [case]})
        put(programs / f"{name}.json", {"isolation": route, "pipelines": [name], "health": {name: case}})
        return case

    for lang in options.builders:
        case = pipeline(lang, lang, shareBuild=True)
        negotiation = call("factory.negotiate", lang)
        assert call("factory.onboard", "program", {"program":lang,"isolation":route})["ready"]
        assert negotiation["ready"] and negotiation["delivery"], negotiation
        request = {"program": lang, "program_sha256": negotiation["program_sha256"], "goal": "Add evidence",
                   "deploy": True, "files": {lang: {"proof.txt": "checked"}}}
        done = call("factory.objective", "launch-" + lang, request)
        assert done["status"] == "completed", done
        assert call("factory.objective", "launch-" + lang, request) == done
        run = call("factory.rollout", "run-" + lang, {"program": lang, "op": "invoke", "pipeline": lang, **case})
        assert run["status"] == "completed" and run["output"].rstrip() == case["expect"], run
        if options.backend != "openshell" and lang in ("rust", "go", "make"):
            assert run["timeline"]["invoke"]["cache"] == "hit", run
        if lang == "make" and options.backend == "docker":
            # The receiver has a different policy vault and signing identity.
            # Only owner rules, a source snapshot and the shared bytes cross over.
            other, remote = setup(root / "receiver", options, "projects")
            put(remote / "runtime.json", cfg)
            for folder in ("sources","templates","pipelines","programs","build-cache"):
                shutil.copytree(factory / folder, remote / folder)
            (remote / "pipelines/make/activation.json").unlink()
            trial = [*other, "do", "factory.objective", "transfer", "--text", json.dumps(request)]
            copied = json.loads(subprocess.check_output(trial, timeout=180))
            assert copied["timeline"]["accept-make"]["cache"] == "hit", copied
            assert (remote / "provenance.key").read_bytes() != (factory / "provenance.key").read_bytes()
            for blob in (remote / "build-cache").iterdir():
                blob.write_bytes(b"invalid")
            corrupt = json.loads(subprocess.check_output([*other,"do","factory.rollout","corrupt","--text",
                json.dumps({"program":"make","op":"check"})], timeout=120))
            assert corrupt["reason"] == "cache_digest_mismatch", corrupt
            print("second device accepted identical bytes and rejected a corrupt entry", flush=True)
        print(lang, "activated, invoked, digest verified", flush=True)

    if options.only_builders:
        return

    calls = []
    code = "import sys\nprint(sum(map(int, sys.stdin.read().split())))\n"

    class Agent(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_POST(self):
            request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            calls.append(self.path)
            answer = {"/plan": {"plan": "Sum the inputs"}, "/build": {"files": {"worker.py": code}},
                      "/review": {"approve": True}}[self.path]
            task = {"status": {"state": "TASK_STATE_COMPLETED"}, "artifacts": [{"parts": [{"text": json.dumps(answer)}]}]}
            response = {"id": request["id"], "jsonrpc": "2.0", "result": {"task": task}}
            self.send_response(200)
            self.end_headers()
            self.wfile.write(json.dumps(response).encode())

    with ThreadingHTTPServer(("127.0.0.1", 0), Agent) as receiver:
        Thread(target=receiver.serve_forever, daemon=True).start()
        roles = {"plan": "planner", "build": "builder", "review": "reviewer"}
        put(factory / "specialists.json", [{"name": k, "rank": i, "roles": [role], "builders": ["python"],
            "enabled": True} for i, (k, role) in enumerate(roles.items())])
        for k in roles:
            put(factory / f"agents/{k}.json", {"url": f"http://127.0.0.1:{receiver.server_port}/{k}"})
        gates = {"editable": ["worker.py"], "integrationCases": [{"input": "4 6", "expect": "10"}],
                 "maxCaseMs": 15000, "mutations": [{"path": "worker.py", "find": "sum(", "replace": "max("}]}
        case = pipeline("auto", "python", **gates, agents={v: "auto" for v in roles.values()})
        result = call("factory.objective", "automatic", {"program": "auto", "goal": "Sum refunds", "deploy": True})
        assert result["status"] == "completed" and calls == ["/plan", "/build", "/review"], (result, calls)
        assert result["timeline"]["verify-auto"]["quality"]["mutations_killed"] == 1
        receiver.shutdown()
    print("autonomous planning, build, mutation, review and delivery passed", flush=True)
    pipeline("left", "python", editable=["worker.py"])
    pipeline("right", "node")
    # Use one template for two Python projects and verify a changed policy invalidates activation.
    recipe = factory / "pipelines/left/recipe.json"
    approved = json.loads(recipe.read_text())
    put(factory / "pipelines/twin/recipe.json", approved)
    put(programs / "twin.json", {"isolation": route, "pipelines": ["twin"]})
    assert call("factory.negotiate", "twin")["pipelines"]["twin"]["pending_activation"]
    program = {"pipelines": ["left", "right"], "isolation": route,
               "health": {"left": case, "right": case}, "rollout": [10, 50, 100], "probeSeconds": 3600,
               "integration": [{"path": ["left", "right"], "input": "1 2", "expect": "3"}]}
    put(programs / "pair.json", program)
    assert "pair" in call("factory.negotiate")["programs"]
    check = call("factory.negotiate", "pair")
    data = {"program": "pair", "goal": "Sum refunds", "deploy": True, "program_sha256": check["program_sha256"],
            "files": {"left": {"worker.py": code}, "right": {"proof.txt": "checked"}}}
    call("factory.objective", "bad-pin", {**data, "program_sha256": "0"*64}, denied=True)
    call("factory.objective", "bad-route", {**data, "isolation": "managed"}, denied=True)
    first = call("factory.objective", "initial", data)
    assert first["status"] == "completed", first
    assert first["release"]["percent"] == 100
    assert call("factory.memory", "left", "Preserve signed input.")[1]["paths"] == ["worker.py"]
    failed = call("factory.objective", "bad-group", {**data, "files": {**data["files"], "right": {"bad": "file"}}})
    assert failed["status"] == "failed", failed
    assert call("factory.progress")["releases"]["pair"]["current"] == first["changes"]
    print("rejected partial group, kept the verified release", flush=True)
    # An integration gate can run on proposals without any deployment policy.
    put(programs / "proposal.json", {key: program[key] for key in ("pipelines", "isolation", "integration")})
    proposal = call("factory.negotiate", "proposal")
    assert proposal["ready"] and not proposal["delivery"], proposal
    edit = {**data, "program": "proposal", "program_sha256": proposal["program_sha256"], "deploy": False}
    checked = call("factory.objective", "check-only", edit)
    assert checked["status"] == "completed" and not checked.get("release"), checked
    call("factory.objective", "no-delivery", {**edit, "deploy": True}, denied=True)
    assert "proposal" not in call("factory.progress")["releases"]
    print("integration-only proposal passed without delivery authority", flush=True)
    second = call("factory.objective", "canary", data)
    assert second["release"]["percent"] == 10, second
    advanced = call("factory.rollout", "promote", {"program": "pair", "op": "advance"})
    assert advanced["release"]["percent"] == 50, advanced
    # Replay after a crash between committing the release and saving the terminal operation.
    path = directory / "operations/promote.json"
    state = json.loads(path.read_text())
    state.update(request={"program": "pair", "op": "advance"}, status="running", finished_ms=None)
    put(path, state)
    put(directory / "pending/promote.json", True)
    with web_service(binary):
        for _ in range(20):
            time.sleep(1)
            if call("factory.progress", "promote")["status"] == "completed":
                break
        else:
            raise RuntimeError("recovery timeout")
    assert call("factory.progress", "promote")["release"]["percent"] == 50
    reverted = call("factory.rollout", "revert", {"program": "pair", "op": "rollback"})
    assert reverted["release"]["current"] == first["changes"] and reverted["release"]["candidate"] is None
    print("canary, restart reconciliation and rollback passed", flush=True)
    # Force a confirmed failed canary probe with a faulty worker that previously passed normal inputs.
    unhealthy = {**data, "files": {**data["files"], "left": {}}}
    unhealthy["files"]["left"]["worker.py"] = "import sys\ns=sys.stdin.read()\nprint(-1 if s=='8' else sum(map(int,s.split())))\n"
    assert call("factory.objective", "unhealthy", unhealthy)["status"] == "completed"
    # A changed health expectation is evaluated manually, while automatic timers stay pinned.
    program["health"]["left"] = {"input": "8", "expect": "8"}
    put(programs / "pair.json", program)
    report = call("factory.rollout", "health-fault", {"program": "pair", "op": "check"})
    assert report["status"] == "failed" and report["release"]["health"] == "rolled_back", report
    assert report["release"]["current"] == first["changes"]
    print("confirmed health failure rolled back to a freshly tested release", flush=True)

    put(programs / "care.json", {"pipelines": ["left"], "isolation": route, "intervalSeconds": 3600,
        "maintenance": [{"kind": kind, "goal": "Keep refunds correct", "files": {"left": {"worker.py": code}}}
                        for kind in ("upgrade", "regression", "cleanup")]})
    call("factory.schedule", "care", "start")
    enrolled = subprocess.check_output([*binary, "enroll", "builder", "observer"], text=True,
                                       env={**os.environ, "USELESS_AUTH_PASSPHRASE": secrets.token_hex(24)})
    tokens = dict(line.split(":", 1) for line in enrolled.splitlines() if line.startswith(("builder:", "observer:")))
    release_path = directory / "releases/pair.json"
    last = json.loads(release_path.read_text())
    put(release_path, {**last, "next_ms": 1})
    with web_service(binary) as origin:
        builder = submit.Device(origin, tokens["builder"])
        observer = submit.Device(origin, tokens["observer"])
        assert builder.call("factory.negotiate", target="left")["ready"]
        req = {"program": "left", "goal": "Sum refunds", "files": {"left": {"worker.py": code}}}
        client.request(builder, "private", req, route, 0)
        for _ in range(120):
            time.sleep(1)
            status = builder.call("factory.progress", target="private")
            scheduled = call("factory.schedule", "care")
            if scheduled.get("last_operation") and status["status"] == "completed":
                record = call("factory.progress", scheduled["last_operation"])
                current = json.loads(release_path.read_text())
                if record["status"] == "completed" and current["last_operation"] != last["last_operation"]:
                    assert current["last_operation"].startswith("auto-") and current["health"] == "passed"
                    break
        else:
            raise RuntimeError((status, scheduled))
        assert not observer.call("factory.progress")["operations"]
        assert observer.call("factory.metrics")["gauges"]["jobs_window"] == 0
        gauges = builder.call("factory.metrics")
        assert gauges["gauges"]["operations_completed"] == 1 and "private" not in json.dumps(gauges)
        assert client.wait(builder, "private", None, 1)["status"] == "completed"
        assert record["maintenance"] == "upgrade"
        assert call("factory.schedule", "care", "stop")["enabled"] is False
    template = factory / "templates/left.json"
    put(template, {"editable": ["worker.py"], "useMemory": False})
    assert call("factory.negotiate", "left")["pipelines"]["left"]["pending_activation"]
    assert not call("factory.monitor")["environments"]
    print("paired agent, caller isolation and maintenance passed", flush=True)


def digest(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True).encode()).hexdigest()


class RecoveryFixture:
    """Scripted device state for the offline recovery loop. Every write drops its reply."""

    def __init__(self, missing_check=False):
        self.missing_check = missing_check
        self.calls, self.ops, self.jobs, self.receipts = [], {}, {}, {}
        self.check_requests = {}
        self.dropped, self.transitions = [], []
        self.base, self.proposed, self.merged = "1" * 40, "2" * 40, "3" * 40
        self.archive = digest(["fixture-archive", self.merged])
        self.checks = {"proposed": (self.proposed, digest(["fixture-archive", self.proposed])),
                       "post-merge": (self.merged, self.archive)}
        self.merge = None
        self.rollbacks = 0
        self.release = {"current": {"app": "step-stable"}, "candidate": None, "percent": 100,
                        "generation": "stable", "health": "passed", "incidents": []}

    def delivery_blocker(self):
        if not self.merge or self.merge.get("state") != "merged":
            return "merge_evidence_missing"
        receipt = self.receipts.get(self.merge["receipt"])
        if not receipt:
            return "merge_evidence_missing"
        if (receipt["verdict"] != "pass" or receipt["head_revision"] != self.merge["revision"]
                or receipt["head_archive"] != self.merge["archive_sha256"]):
            return "merge_verdict_mismatch"
        if not self.merge.get("approval"):
            return "target_approval_required"
        return None

    def switch(self, name, **changes):
        self.release.update(changes, generation=name)
        self.transitions.append(name)

    def write(self, action, target, body):
        program = body.get("program")
        if action == "factory.submit":
            check_id = body["verification"]
            revision, archive = self.checks[check_id]
            self.check_requests[target] = dict(body)
            passed = not (self.missing_check and check_id == "post-merge")
            if passed:
                self.receipts[target] = {"kind": "useless.os/verification/v1", "job": target, "verdict": "pass",
                                         "head_revision": revision, "head_archive": archive}
            job = {"name": target, "verification": True, "status": "completed" if passed else "failed",
                   "verified": passed, "cleanup": "clear"}
            self.jobs[target] = job
            return job
        op = {"name": target, "program": program, "status": "completed", "action": action}
        if action == "factory.objective" and not body.get("deploy"):
            change = "step-" + digest(target)[:32]
            artifact = digest([change, "patch"])
            self.jobs[change] = {"name": change, "status": "completed", "cleanup": "clear", "verified": True,
                                 "verification": "passed", "artifact_sha256": artifact}
            op["changes"] = {"app": change}
        elif action == "factory.objective":
            candidate = {"app": "step-" + digest(target)[:32]}
            self.switch(target, candidate=candidate, percent=10, health="passed")
            op["changes"] = candidate
        elif action == "factory.rollout" and body.get("op") == "advance":
            if self.release["candidate"]:
                incident = {"operation": target, "cause": "canary_degraded", "recovery": "rolled_back",
                            "status": "blocked",
                            "escalation": {"id": digest(["app", self.release["generation"], "canary_degraded"]),
                                           "next_action": "inspect_incident"}}
                self.switch(target, candidate=None, percent=100, health="rolled_back", incidents=[incident])
                self.rollbacks += 1
                op.update(status="failed", reason="canary_degraded", next_action="inspect_incident")
            else:
                op.update(status="failed", reason="no_canary")
        else:
            raise KeyError(action)
        if body.get("deploy") or action == "factory.rollout":
            op["release"] = json.loads(json.dumps(self.release))
        self.ops[target] = op
        return op

    def handle(self, action, target=None, text=None):
        body = json.loads(text) if text and action != "factory.artifacts" else text
        self.calls.append((action, target, body))
        if action == "factory.negotiate":
            info = {"program": target, "program_sha256": "a" * 64, "isolation": "container", "environment": "staging",
                    "ready": True, "rollout_ready": True, "delivery": True, "storage_ready": True, "blocked": [],
                    "pipelines": {"app": {"workflow_sha256": "b" * 64}}}
            if body is None:
                return info
            deploy = body.get("deploy", False)
            plan = {"delivery": deploy}
            blocked = []
            if deploy:
                reason = self.delivery_blocker()
                if reason:
                    blocked.append(reason)
                else:
                    plan["merged_source"] = digest(self.merge)
            return {**info, "simulation": True, "plan": plan, "blocked": blocked, "ready": not blocked}
        if action == "factory.discover":
            return {"pipelines": {"app": {"github": "acme/app", "workflow_sha256": "b" * 64}}, "verification": {}}
        if action == "factory.onboard":
            ready = target == "build" and body["verification"] in self.checks and body["isolation"] == "container"
            return {"task": "verification", "request": body, "ready": ready,
                    "blocked": [] if ready else ["verification_unavailable"],
                    "isolation": "container", "missing_actions": [], "native_fallback": False}
        if action == "factory.status":
            if body is not None and target in self.check_requests:
                if body != self.check_requests[target]:
                    raise ValueError("job_name_conflict")
                return {**self.jobs[target], "request_matches": True}
            return self.jobs[target]
        if action == "factory.artifacts":
            artifact = self.jobs[target]["artifact_sha256"]
            return {"artifact_sha256": artifact, "payload": json.dumps({"artifact_sha256": artifact})}
        if action == "factory.progress":
            if target is None:
                return {"operations": list(self.ops.values()),
                        "releases": {"app": json.loads(json.dumps(self.release))}}
            return self.ops[target]
        if action in ("factory.objective", "factory.rollout", "factory.submit"):
            store = self.jobs if action == "factory.submit" else self.ops
            if target in store:
                return store[target]
            if action == "factory.objective" and body.get("deploy") and self.delivery_blocker():
                raise PermissionError(self.delivery_blocker())
            self.write(action, target, body)
            self.dropped.append(target)
            raise ConnectionResetError(target)
        raise KeyError(action)


def fixture_device(state):
    """Use the real Device client over an in-memory connection."""
    device = submit.Device("http://127.0.0.1:1", secrets.token_hex(16))

    class Connection:
        def request(self, method, path, body, headers):
            self.path, self.body = path, json.loads(body) if body else None

        def getresponse(self):
            if self.path == "/a2c/tools":
                names = ("sandbox.status", "factory.submit", "factory.status", "factory.onboard", "factory.discover")
                out = {"tools": [{"name": n} for n in names]}
            else:
                message = self.body
                out = {"type": "TOOL_RESULT", "session_id": message["session_id"],
                       "tool_call_id": message["tool_call_id"]}
                try:
                    result = state.handle(message["tool"], **message["args"])
                    out.update(status="success", output=json.dumps(result))
                except ConnectionResetError:
                    raise http.client.RemoteDisconnected("lost reply") from None
                except (KeyError, PermissionError):
                    out.update(status="denied")
            self.payload, self.status = json.dumps(out).encode(), 200
            return self

        def read(self, size):
            return self.payload[:size]

        def close(self):
            pass

    device.connect = Connection
    return device


def recovery_loop(root, missing_check=False):
    """Drive the real clients through one simulated repair, rollout and recovery."""
    from examples.factory import application, issue
    started = time.monotonic()
    state = RecoveryFixture(missing_check)
    interventions, blocked, stages = [], [], []
    plans = 0

    def stage_done(name):
        stages.append({"stage": name, "elapsed_ms": round((time.monotonic() - started) * 1000, 1)})

    def verify(check_id, revision):
        report = submit.run(device, check_id, submit.verification_request(check_id, "1"), 0)
        receipt = state.receipts.get(check_id)
        return (report.get("status") == "completed" and report.get("verified") is True and report.get("cleanup") == "clear"
                and receipt is not None and receipt["head_revision"] == revision)

    def send(name, body):
        try:
            return client.request(device, name, body, "container", 0)
        except (OSError, http.client.HTTPException):
            return client.wait(device, name, None, 0, body["program"])

    payload = {"objective": "Release the verified repair", "deploy": True, "environment": "staging",
               "isolation": "container"}
    device = fixture_device(state)
    ticket = {"number": 12, "state": "open", "title": "Totals are wrong", "body": "Repair totals",
              "updated_at": "2026-01-01T00:00:00Z", "repository_url": "https://api.github.com/repos/acme/app"}
    journal = Path(root) / "journal"
    intake = issue.objective(device, "app", ticket, 12, repo="acme/app", journal=journal)
    assert issue.objective(device, "app", ticket, 12, repo="acme/app", journal=journal)["name"] == intake["name"]
    assert intake["status"] == "completed", intake
    stage_done("issue_intake")

    submit.collect_evidence(device, intake["changes"]["app"])
    assert verify("proposed", state.proposed)
    stage_done("checked_repair")

    early = application.inspect(device, "app", payload, plan=True)
    assert early["ready"] is False and "merge_evidence_missing" in early["blocked"], early
    blocked.append({"stage": "premature_delivery", "reason": early["blocked"][0]})
    try:
        device.call("factory.objective", target="premature", text=json.dumps(application.objective("app", payload)))
    except RuntimeError:
        pass
    assert "premature" not in state.ops and not state.transitions
    stage_done("premature_delivery_denied")

    # The operator's own independent observation of an externally merged change.
    observed = {"state": "merged", "method": "squash", "proposed": state.proposed, "revision": state.merged,
                "archive_sha256": state.archive}
    interventions.append("observe_merge")
    stage_done("merged_observation")

    delivered = False
    if not verify("post-merge", observed["revision"]):
        blocked.append({"stage": "post_merge_verification", "reason": "verification_missing"})
    else:
        stage_done("post_merge_verification")
        state.merge = {**observed, "receipt": "post-merge",
                       "approval": {"program": "app", "environment": "staging", "isolation": "container",
                                    "archive_sha256": observed["archive_sha256"]}}
        interventions.append("approve_target")
        plans += 1
        plan = application.inspect(device, "app", payload, plan=True)
        assert plan["ready"] is True and plan["plan"]["merged_source"] == digest(state.merge), plan
        stage_done("deployment_planning")
        done = send("deliver", application.objective("app", payload))
        assert done["status"] == "completed" and done["release"]["candidate"], done
        stage_done("canary")

        recovery = send("observe", {"program": "app", "op": "advance"})
        assert recovery["reason"] == "canary_degraded", recovery
        again = client.request(device, "observe", {"program": "app", "op": "advance"}, "container", 0)
        assert again == recovery
        stage_done("recovery")

        release = device.call("factory.progress")["releases"]["app"]
        assert release["current"] == {"app": "step-stable"} and release["health"] == "rolled_back", release
        assert release["incidents"][0]["escalation"]["next_action"] == "inspect_incident"
        interventions.append("inspect_incident")
        stage_done("incident_readback")
        delivered = True

    actions = [call[0] for call in state.calls]
    report = {
        "simulated": True, "physical_trials": 0, "live_releases": 0, "delivered_to_canary": delivered,
        "stages": stages, "interventions": interventions, "blocked": blocked,
        "generation_transitions": list(state.transitions), "lost_replies": list(state.dropped),
        "elapsed_ms": round((time.monotonic() - started) * 1000, 1),
        "counts": {
            "objectives": sum(1 for name in state.ops if name.startswith("ticket-")),
            "deliveries": sum(1 for op in state.ops.values() if op["action"] == "factory.objective"
                              and not op["name"].startswith("ticket-")),
            "merge_calls": sum(1 for a in actions if "merge" in a or a == "factory.publish"),
            "rollbacks": state.rollbacks,
            "incidents": len(state.release["incidents"]),
        },
        "post_merge_plans": plans,
        "writes": [call[1] for call in state.calls
                   if call[0] in ("factory.objective", "factory.rollout", "factory.submit")],
        "actions": sorted(set(actions)),
        "cost": None,
    }
    return report


if __name__ == "__main__" and sys.argv[1:] == ["--recovery-fixture"]:
    with tempfile.TemporaryDirectory(prefix="factory-recovery-") as folder:
        print(json.dumps(recovery_loop(folder), indent=2))
    sys.exit(0)

if __name__ == "__main__":
    parser = arguments()
    parser.add_argument("--builders", nargs="*", default=["make", "go", "rust", "node", "python"])
    parser.add_argument("--only-builders", action="store_true")
    parser.add_argument("--report", type=Path, help="Save a sanitized record after the full Docker run")
    with tempfile.TemporaryDirectory(prefix="factory-controller-") as folder:
        args = parser.parse_args()
        if args.report and (args.backend != "docker" or args.only_builders or set(args.builders) != {"go","rust","make","node","python"}):
            parser.error("--report requires the complete Docker trial")
        check(Path(folder), args)
        if args.report:
            put(args.report, {
                "finished_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
                "script": "scripts/controller_smoke.py", "backend": "docker",
                "scripted": True, "hosts": 1, "physical_trials": 0,
                "activated_and_invoked": sorted(args.builders),
                "passed": ["planner_builder_reviewer", "mutation_gate", "two_repositories",
                           "partial_group_rejected", "integration_without_deployment", "canary", "restart_without_double_advance",
                           "rollback", "failed_probe_recovery", "scheduled_probe", "maintenance",
                           "scoped_metrics", "paired_caller", "cache_transfer", "corrupt_cache_rejected"]
            })
