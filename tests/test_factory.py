"""Check the agent client against the published examples without a live gateway."""
import hashlib
import json
import subprocess
import sys
import tempfile
from pathlib import Path
import re
import unittest
from unittest.mock import patch

from examples.factory import events, issue, submit

GUIDE = (Path(__file__).resolve().parents[1] / "docs/SOFTWARE_FACTORY.md").read_text()


class Fixture:
    def __init__(self):
        self.calls = []
        self.tools = ["sandbox.status", "factory.solve", "factory.submit", "factory.status", "sandbox.run"]
        self.config = {"status": "connected", "backend": "openshell", "inline_python": True, "generate_python": True}

    def request(self, path):
        assert path == "/a2c/tools"
        return {"tools": [{"name": tool} for tool in self.tools]}

    def call(self, action, **args):
        self.calls.append((action, args))
        if action == "sandbox.status":
            return self.config
        if action == "factory.status":
            return {"status": "completed", "verified": True, "cleanup": "clear"}
        return {"status": "queued"}


class FactoryClientTests(unittest.TestCase):
    def test_issue_requires_verified_evidence_and_explicit_authority(self):
        ticket = {"number": 27, "state": "open", "title": "Refunds", "body": "Include negative amounts."}
        digest = hashlib.sha256(b"change").hexdigest()
        config = {"github": "owner/repo", "builder": True, "publish": True, "workflow_sha256": "first"}
        result = {"status": "completed", "verified": True, "verification": "passed", "workflow_sha256": "first",
                  "cleanup": "clear", "artifact_sha256": digest}
        device = Fixture()
        def respond(action, **args):
            device.calls.append((action, args))
            if action == "factory.discover":
                return {"pipelines": {"refunds": config}}
            if action == "factory.publish":
                self.assertEqual(args["text"], digest)
                return {"draft": True}
            self.assertEqual(action, "factory.artifacts")
            if args["text"] == "patch":
                return {"patch": "change", "artifact_sha256": digest}
            return {"payload": json.dumps({"artifact_sha256": digest})}
        device.call = respond
        def attempt(**opts):
            return issue.repair(device, "refunds", ticket, 27, **opts)
        with patch.object(issue, "run", return_value=result):
            first = attempt(repo="owner/repo")
            self.assertNotIn("factory.publish", [a for a, _ in device.calls])
            self.assertEqual(first, attempt(repo="owner/repo"))
            config["workflow_sha256"] = "second"
            with self.assertRaises(RuntimeError):
                attempt(repo="owner/repo", draft=True)
            result["workflow_sha256"] = "second"
            next_job = attempt(repo="owner/repo", draft=True)
            self.assertNotEqual(first["job"], next_job["job"])
            self.assertTrue(next_job["publication"]["draft"])
            with self.assertRaises(RuntimeError):
                attempt(repo="other/repo", draft=True)
            config["publish"] = False
            with self.assertRaises(RuntimeError):
                attempt(repo="owner/repo", draft=True)
            config["publish"] = True
            result["artifact_sha256"] = "wrong"
            with self.assertRaises(RuntimeError):
                attempt(repo="owner/repo", draft=True)
            self.assertEqual(1, sum(a == "factory.publish" for a, _ in device.calls))
        for bad in ({"state": "closed"}, {"pull_request": {}}, {"number": 21}, {"body": "a"*4097}):
            with self.assertRaises(ValueError):
                issue.issue_goal({**ticket, **bad}, 27)

    def test_inventory_is_bounded_and_explicit_about_gaps(self):
        script = Path(__file__).resolve().parents[1] / "src/factory/managed/inventory.py"
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            def scan():
                return json.loads(subprocess.check_output([sys.executable, "-I", str(script), ""], cwd=root))
            self.assertTrue(scan()["partial"])
            (root / "go.mod").write_text("require (\n  example.com/log v1.0.0 // indirect\n)\n")
            (root / "requirements.txt").write_text("example==1.0\n")
            (root / "package-lock.json").write_text(json.dumps({"packages": {"node_modules/test": {"version": "2"}}}))
            self.assertFalse(scan()["partial"])
            self.assertEqual(len(scan()["packages"]), 3)
            (root / "Cargo.lock").write_text("not a lockfile")
            self.assertTrue(scan()["partial"])
            (root / "requirements.txt").write_text("".join(f"a{n}==1\n" for n in range(100)))
            self.assertEqual(96, len(scan()["packages"]))

    @patch("time.sleep")
    def test_guide_and_client_agree(self, _sleep):
        examples = [json.loads(block) for block in re.findall(r"```json\n(.*?)\n```", GUIDE, re.S)]
        start = next(item for item in examples if item.get("tool") == "sandbox.run")
        snippets = {
            "sandbox.run": json.loads(start["args"]["text"]),
            "factory.submit": next(item for item in examples if "source" in item),
            "factory.solve": next(item for item in examples if "goal" in item),
        }
        self.assertIn(f"do sandbox.run {start['args']['target']} {start['args']['text']}", GUIDE)
        for tool, job in snippets.items():
            with self.subTest(tool=tool):
                device = Fixture()
                report = submit.run(device, "answer-demo", job, 20)
                self.assertTrue(report["verified"])
                self.assertEqual([name for name, _ in device.calls], ["sandbox.status", tool, "factory.status"])
                self.assertEqual(json.loads(device.calls[1][1]["text"]), job)
                self.assertEqual(device.calls[2][1], {"target": "answer-demo"})

    def test_uses_selected_backend_without_overriding_caller_constraints(self):
        job = {"source": {"repo": "local:example"}, "task": "demo"}
        for backend in ("openshell", "docker", "kata"):
            device = Fixture()
            device.config["backend"] = backend
            submit.run(device, "example", job, 0)
            self.assertEqual(json.loads(device.calls[1][1]["text"])["source"]["backend"], backend)
            self.assertNotIn("backend", job["source"])
        with self.assertRaisesRegex(RuntimeError, "does not match"):
            submit.run(device, "wrong", {"source": {"backend": "openshell"}}, 0)
        self.assertEqual(device.calls[-1][0], "sandbox.status")

    def test_pipeline_and_incident_do_not_use_inline_python(self):
        device = Fixture()
        device.tools.extend(["factory.execute", "factory.event"])
        device.config.update(inline_python=False, generate_python=False)
        for tool, fields in [("factory.execute", {"goal": "repair"}), ("factory.event", {"event": "alert", "signal": "wrong total"})]:
            job = {"pipeline": "refunds", **fields}
            submit.run(device, "fix", job, 0)
            self.assertEqual(device.calls[-1][0], tool)
            self.assertEqual(json.loads(device.calls[-1][1]["text"]), job)

    def test_incident_redelivery_keeps_the_original_name_and_never_publishes(self):
        device = Fixture()
        device.tools.append("factory.event")
        event = {"event": "alert", "id": "incident-123", "signal": "Failed"}
        first = events.forward(device, "refunds", event)
        self.assertEqual(first, events.forward(device, "refunds", event))
        self.assertNotEqual(first, events.forward(device, "other", event))
        self.assertNotIn("incident-123", json.dumps(device.calls))
        with self.assertRaises(ValueError):
            events.forward(device, "refunds", {**event, "publish": True})
        self.assertEqual({name for name, _ in device.calls}, {"factory.event", "sandbox.status"})

    def test_resume_never_resubmits(self):
        device = Fixture()
        submit.run(device, "existing", None, 0)
        self.assertEqual(device.calls, [("factory.status", {"target": "existing"})])

    def test_missing_permission_or_opt_in_stops_submission(self):
        device = Fixture()
        device.tools.remove("factory.submit")
        with self.assertRaises(RuntimeError):
            submit.run(device, "missing", {"source": {}}, 0)
        self.assertFalse(device.calls)
        device.config.update(inline_python=False, generate_python=False)
        for job in [{"goal": "write an adder"}, {"python": "print(42)"}]:
            with self.assertRaises(RuntimeError):
                submit.run(device, "disabled", job, 0)
        self.assertEqual(device.calls, [("sandbox.status", {})] * 2)

    def test_token_transport_requires_loopback_or_https(self):
        for url in ["http://example.org", "https://user@example.org", "https://example.org/prefix"]:
            with self.assertRaises(ValueError):
                submit.Device(url, "example")
        for url in ["http://127.0.0.1:8787", "https://example.org"]:
            submit.Device(url, "example")

    def test_distinct_poll_ids(self):
        device = submit.Device("http://127.0.0.1:8787", "example")
        reply = {"status": "success", "output": "{}"}
        with patch.object(device, "request", return_value=reply) as request:
            for _ in range(2):
                device.call("factory.status", target="work")
        first, second = (call.args[1] for call in request.call_args_list)
        self.assertEqual(first["session_id"], second["session_id"])
        self.assertNotEqual(first["tool_call_id"], second["tool_call_id"])
