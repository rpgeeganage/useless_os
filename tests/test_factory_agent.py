"""Local contracts for program and job automation."""
import contextlib
import io
import json
import unittest
from unittest.mock import patch, Mock

from examples.factory import program, submit


class Sandbox(unittest.TestCase):
    def test_resolve_only_authorized_candidates(self):
        job = dict(language="go", code="package main", candidates=["microvm", "gvisor"])
        device = Mock()
        device.request.return_value = {"tools": [{"name": name} for name in
                                                  ["sandbox.status", "factory.status", "factory.onboard", "sandbox.run"]]}
        gate = dict(task="sandbox", isolation="gvisor", backend="gvisor", ready=True,
                    status="connected", blocked=[], missing_actions=[])
        for wrong in (dict(isolation="container", backend="docker"), dict(backend="docker"), dict(blocked=["denied"])):
            device.call.return_value = {**gate, **wrong}
            with self.assertRaises(RuntimeError):
                submit.run(device, "example", job, 0)
        with self.assertRaises(ValueError):
            submit.run(device, "example", dict(job, isolation="microvm"), 0)
        self.assertTrue(all(call.args == ("factory.onboard",) for call in device.call.call_args_list))
        device.call.side_effect = [gate, dict(status="queued", name="example", isolation="gvisor", backend="gvisor")]
        submit.run(device, "example", job, 0)
        sent = json.loads(device.call.call_args.kwargs["text"])
        self.assertEqual(sent, dict(language="go", code="package main", isolation="gvisor"))

    def test_pinned_default_session_and_early_close(self):
        device = Mock()
        device.request.return_value = {"tools": [{"name": t} for t in
                                                  ["sandbox.status","factory.onboard","factory.status","sandbox.run"]]}
        device.call.side_effect = [
            dict(task="sandbox", isolation="managed", backend="docker", ready=True, status="connected"),
            dict(name="start", isolation="managed", backend="docker", status="queued"),
            dict(name="start", cleanup="clear"),
        ]
        submit.run(device, "start", {"python":"print(42)", "session":{"ttl_seconds":80,"max_runs":3}}, 0)
        self.assertEqual(json.loads(device.call.call_args.kwargs["text"])["isolation"],"managed")
        with patch.object(submit.Device, "from_env", return_value=device), \
                patch("sys.argv", ["submit", "start", "--close-session"]), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(submit.main(),0)
        device.call.assert_called_with("factory.cancel",target="start",text="session")

    def test_reuse_is_not_clear_cleanup(self):
        kept = dict(status="completed", verified=True, cleanup="retained")
        self.assertEqual(submit.completion(kept, 0), ("cleanup_required", 2))
        kept["session"] = {"id":"uos-job-sample"}
        self.assertEqual(submit.completion(kept, 0), ("session_retained", 0))
        self.assertEqual(submit.completion(dict(kept,verified=False), 0)[1], 2)


class Completion(unittest.TestCase):
    def test_process_never_signals_success_before_completion(self):
        for status in ("queued", "running", "waiting", "cancellation_requested", "failed", "cancelled", "completed"):
            with self.subTest(status=status), patch.object(program.Device, "from_env") as device, \
                    patch("sys.argv", ["program", "progress", "trial", "--wait", "0"]), \
                    contextlib.redirect_stdout(io.StringIO()) as out:
                device.return_value.call.return_value = {"name": "trial", "status": status}
                terminal = status in ("completed", "failed", "cancelled")
                self.assertEqual(program.main(), int(status != "completed") if terminal else 2)
                self.assertEqual(json.loads(out.getvalue())["outcome"], status if terminal else "pending")
                device.return_value.call.assert_called_once_with("factory.progress", target="trial")

    def test_summary_and_issue_wait_are_machine_readable(self):
        from examples.factory import issue
        for status, code, outcome in (("queued", 2, "pending"), ("failed", 1, "failed"), ("other", 2, "unknown")):
            report = {"name": "counter", "status": status, "cleanup": "clear", "output": "private"}
            with patch.object(submit.Device, "from_env") as device, \
                    patch("sys.argv", ["submit", "counter", "--summary"]), \
                    contextlib.redirect_stdout(io.StringIO()) as out:
                device.return_value.call.return_value = report
                self.assertEqual(submit.main(), code)
                self.assertNotIn("private", out.getvalue())
                self.assertEqual(json.loads(out.getvalue())["outcome"], outcome)
            with patch.object(issue.Device, "from_env"), \
                    patch.object(issue, "repair", side_effect=issue.UnverifiedJob("counter", report, 0)), \
                    patch("sys.argv", ["issue", "counter", "42", "--wait", "0"]), \
                    contextlib.redirect_stdout(io.StringIO()) as out:
                self.assertEqual(issue.main(), code)
                self.assertEqual(json.loads(out.getvalue())["outcome"], outcome)

    def test_unknown_and_wrong_replies_are_rejected_even_at_deadline(self):
        for row in ({"name": "trial", "status": "unknown"}, {"name": "trial"}, [], {"name": "x", "status": "completed"}):
            with self.assertRaises(RuntimeError):
                program.wait(Mock(), "trial", row, 0)
        self.assertEqual(submit.completion({"status": "waiting"}, 1), ("timed_out", 2))
        self.assertEqual(submit.completion({"status": "completed"}, 0), ("cleanup_required", 2))
        self.assertEqual(submit.completion({"status": "other", "cleanup": "clear"}, 0), ("unknown", 2))


class AgentLifecycle(unittest.TestCase):
    def test_requirement_contracts_and_ambiguity(self):
        from examples.factory import provision
        for text, expected in [("an inventory counter API", "api"), ("a web page", "web"),
                               ("deduplicate records", "worker"), ("scheduled totals", "scheduled")]:
            self.assertEqual(provision.select(text), expected)
        for text in ("worker", "web page and counter", "", None):
            with self.assertRaises(ValueError):
                provision.select(text)

    def test_environment_and_program_binding(self):
        from examples.factory import application
        request = dict(environment="staging", isolation="container", program_sha256="a"*64)
        conn = Mock()
        conn.call.return_value = dict(request, program="counter", ready=True)
        for change in ({"environment": "production"}, {"isolation": "gateway"}, {"program_sha256": "b"*64}):
            with self.assertRaises(ValueError):
                application.operate(conn, "suspend", "counter", dict(request, **change))
        self.assertTrue(all(c.args[0] == "factory.negotiate" for c in conn.call.call_args_list))
        with self.assertRaises(ValueError):
            application.objective("counter", {"objective": "counter", "deploy": "true"})

    def test_placement_does_not_dispatch_or_downgrade(self):
        from examples.factory import application
        request = dict(environment="testing", isolation="container", program_sha256="a"*64,
                       profiles=["small", "enough", "different"], objective="test")
        info = dict(request, program="test", lifecycle="enabled", ready=True, storage_ready=True, backend="docker",
                    plan={"estimate": {"cpu": 1, "memory_mib": 512, "disk_mib": 128}}, simulation=True)
        devices = {}
        for name, ram in [("small", 128), ("enough", 512), ("different", 2048)]:
            device = Mock()
            device.call.return_value = dict(info, resources=dict(cpu=1, ram_mib=ram, free_mib=ram, parallel_jobs=1),
                                            environment="testing" if name != "different" else "production")
            devices[name] = device
        with patch.object(application.pool, "pairing", return_value=("pin", "scope")), \
                patch.object(application.pool, "connect", side_effect=lambda name, pin: devices[name]):
            result = application.choose("test", request)
        self.assertEqual(result["profile"], "enough")
        self.assertFalse(result["submitted"])
        for profile, conn in devices.items():
            self.assertEqual(conn.call.call_count, 1 if profile == "different" else 2)
            self.assertEqual(conn.call.call_args_list[0].kwargs, {"target": "test"})
            self.assertTrue(all(call.args[0] == "factory.negotiate" for call in conn.call.call_args_list))

    def test_approved_dependency_versions_and_tamper(self):
        from pathlib import Path
        from tempfile import TemporaryDirectory
        from examples.factory import maintenance, provision
        pin = provision.digest(b"example")
        profile = {"wheels": {"sample==1.9": pin, "sample==1.10": pin, "sample==2.0rc1": pin}}
        result = maintenance.updates(profile, "sample==1.8\nunknown==2.0\n")
        self.assertEqual(result["requirements.txt"], "sample==1.10\nunknown==2.0\n")
        with self.assertRaises(ValueError):
            maintenance.updates(profile, "sample>=1")
        with TemporaryDirectory() as folder:
            root, output = Path(folder), Path(folder)/"offline"
            path = "wheels/" + pin + ".whl"
            provision.install(root, {path: b"example"})
            maintenance.cache(root, profile, output, "export")
            maintenance.cache(root/"destination", profile, output, "import")
            self.assertEqual((root/"destination"/path).read_bytes(), b"example")
            (output/path).write_bytes(b"wrong")
            with self.assertRaisesRegex(ValueError, "digest"):
                maintenance.cache(root/"destination", profile, output, "import")

    def test_specialists_must_be_preapproved(self):
        from pathlib import Path
        from tempfile import TemporaryDirectory
        from examples.factory import maintenance, provision
        with TemporaryDirectory() as folder:
            root = Path(folder)
            roster = [{"name":"approved","rank":1,"enabled":True}]
            report = dict(status="completed", cleanup="clear", verification="passed", specialists={"approved":1, "other":3})
            provision.install(root, {"specialists.json": provision.encode(roster),
                                      "installed/operator/jobs/test.json": provision.encode({"report": report})})
            before = maintenance.rank(root, False)
            self.assertEqual(before["roster"], [dict(roster[0], trials=1, accepted=1)])
            self.assertEqual(json.loads((root/"specialists.json").read_bytes()), roster)
            self.assertTrue(maintenance.rank(root, True)["updated"])

    def test_reject_overwriting_approvals_or_following_links(self):
        from pathlib import Path
        from tempfile import TemporaryDirectory
        from examples.factory import provision
        with TemporaryDirectory() as folder:
            root = Path(folder)
            provision.install(root, {"programs/item.json": b"approved"})
            (root/"link").symlink_to(root/"programs")
            for path in ("../other.json", "programs/item.json", "link/other.json"):
                with self.assertRaises(ValueError):
                    provision.install(root, {path: b"changed"})
            self.assertEqual((root/"programs/item.json").read_bytes(), b"approved")
