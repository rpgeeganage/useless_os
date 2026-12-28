"""Deterministic program admission, agent client and dependency checks."""
import contextlib
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest.mock import Mock, patch

from examples.factory import metrics, pool, program, submit

path = Path(__file__).resolve().parents[1] / "src/factory/managed/survey.py"
spec = importlib.util.spec_from_file_location("survey", path)
survey = importlib.util.module_from_spec(spec)
spec.loader.exec_module(survey)


class Packs(unittest.TestCase):
    def restore(self, root, builder="node", member="lib/component.js", link=False, tamper=False):
        (root / survey.MANIFESTS[builder]).write_text("approved manifest")
        blob = root / "approved.tar.gz"
        with tarfile.open(blob, "w:gz") as archive:
            entry = tarfile.TarInfo(member)
            if link:
                entry.type = tarfile.SYMTYPE
                entry.linkname = "/outside"
                archive.addfile(entry)
            else:
                entry.size = 5
                archive.addfile(entry, io.BytesIO(b"hello"))
        digest = hashlib.sha256(blob.read_bytes()).hexdigest()
        if tamper:
            blob.write_bytes(b"changed")
        key = survey.pack_key(root, builder)
        survey.restore_pack(root, builder, key, digest, blob)
        return root / ("node_modules" if builder == "node" else "vendor")

    def test_restore_offline_builder_inputs(self):
        for builder in ("go", "rust", "make", "node"):
            with self.subTest(builder=builder), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                folder = self.restore(root, builder)
                self.assertEqual((folder / "lib/component.js").read_bytes(), b"hello")
                if builder == "rust":
                    self.assertIn('\ndirectory="vendor"\n', (root / ".cargo/config.toml").read_text())
                with self.assertRaisesRegex(ValueError, "unapproved_manifest"):
                    survey.dependencies(root, builder, {}, [builder])

    def test_refuse_unsafe_or_changed_packs(self):
        for opts in [{"member": "../worker"}, {"member": "/outside"}, {"link": True}, {"tamper": True}]:
            with self.subTest(opts=opts), tempfile.TemporaryDirectory() as tmp:
                with self.assertRaises(ValueError):
                    self.restore(Path(tmp), **opts)


class Admission(unittest.TestCase):
    def test_reservations_and_identity(self):
        digest = "a" * 64
        request = dict(pipeline="repair", isolation="container", workflow_sha256=digest)
        info = dict(ready=True, tier="large", backend="docker", parallel_jobs=4, busy=1,
                    pipeline={"workflow_sha256": digest},
                    resources={"cpu": 6, "ram_mib": 4000, "free_mib": 1000},
                    reserved={"cpu": 4, "ram_mib": 2000, "disk_mib": 200})
        def choice(**needs):
            return pool.placement({"node": info}, request, "compact", 1, 0, needs)
        self.assertEqual(choice(cpu=2, ram_mib=2000, disk_mib=544), "node")
        for limits in ({"cpu": 3}, {"ram_mib": 2001}, {"disk_mib": 545}):
            self.assertIsNone(choice(**limits))
        info["pipeline"] = {"workflow_sha256": "b" * 64}
        self.assertIsNone(choice())
        self.assertTrue(all(pool.simulate()["fault_checks"].values()))

    def test_duration_and_forecast(self):
        with contextlib.closing(pool.database(None)) as db:
            for t, free in ((0, 900), (30, 870), (60, 840)):
                limit = pool.forecast(db, "device", free, t, 300)
            self.assertEqual(limit, 540)
            self.assertEqual(pool.forecast(db, "device", 950, 70, 300), 950)
        candidates = {"edge": dict(ready=True, tier="compact", backend="docker", parallel_jobs=1, busy=0),
                      "server": dict(ready=True, tier="large", backend="docker", parallel_jobs=4, busy=0)}
        for seconds, expected in ((1, "edge"), (3600, "server")):
            self.assertEqual(pool.placement(candidates, {"isolation": "container"}, "compact", 1, 0,
                                            {"seconds": seconds}), expected)

    def test_request_retains_placement_requirements(self):
        with contextlib.closing(pool.database(None)) as db, patch.object(pool, "pairing", return_value=["dev","pin"]):
            request = dict(pipeline="repair", goal="fix", isolation="container")
            def add(resources):
                pool.enqueue(db, "fix", "billing", ["node"], request, resources=resources)
            with self.assertRaisesRegex(ValueError, "workflow_sha256"):
                add({})
            request["workflow_sha256"] = "a" * 64
            add({"cpu": 2})
            with self.assertRaisesRegex(ValueError, "conflict"):
                add({"cpu": 3})
            with self.assertRaisesRegex(ValueError, "resource"):
                add({"cpu": -1})
            self.assertEqual(json.loads(db.execute("SELECT resources FROM requirements").fetchone()[0]), {"cpu": 2})

    def test_client_stops_on_drift_and_polls_same_operation(self):
        check = dict(program="sales", ready=True, program_sha256="a"*64, isolation="container", pipelines={})
        device = Mock()
        device.call.return_value = check
        for extra in ({"deploy": True}, {"program_sha256": "b"*64}, {"isolation": "gateway"}):
            with self.assertRaises(ValueError):
                program.request(device, "trial", {"program": "sales", **extra}, "container", 0)
        self.assertTrue(all(c.args[0] == "factory.negotiate" for c in device.call.call_args_list))
        device.call.side_effect = [check, dict(name="trial", status="queued", program="sales"),
                                   dict(name="trial", status="completed", program="sales")]
        with patch.object(program.time, "sleep"):
            result = program.request(device, "trial", {"program":"sales","goal":"add"}, "container", 2)
        self.assertEqual(result["status"], "completed")
        submit_call, poll = device.call.call_args_list[-2:]
        self.assertEqual(json.loads(submit_call.kwargs["text"])["program_sha256"], "a"*64)
        self.assertEqual(poll.args[0], "factory.progress")
        self.assertEqual(poll.kwargs["target"], "trial")

    def test_active_snapshot_can_run_while_build_source_is_unavailable(self):
        info = dict(program="sales", ready=False, rollout_ready=True, delivery=True, program_sha256="a"*64,
                    isolation="container", pipelines={}, service={"routes":[]})
        device=Mock()
        device.call.side_effect=[info,dict(name="read",status="completed",program="sales")]
        result=program.request(device,"read",dict(program="sales",op="service-status"),"container",0)
        self.assertEqual(result["status"],"completed")
        self.assertEqual(device.call.call_args.args[0],"factory.rollout")
        device.call.side_effect=[info,{**info,"rollout_ready":False}]
        for body in (dict(program="sales",goal="repair"),dict(program="sales",op="service-start")):
            with self.assertRaises(ValueError):
                program.request(device,"blocked",body,"container",0)

    def test_service_control_during_worker_outage(self):
        info = dict(program="sales", ready=False, rollout_ready=False, delivery=True, program_sha256="b"*64,
                    isolation="container", service={"routes":[]}, service_control_ready=True)
        device = Mock()
        device.call.side_effect = [info, dict(name="stop",status="completed",program="sales"), info,
                                   {**info, "service_control_ready":False}]
        result = program.request(device, "stop", dict(program="sales",op="service-stop"), "container", 0)
        self.assertEqual(result["status"], "completed")
        for op in ("request", "service-stop"):
            with self.assertRaises(ValueError):
                program.request(device, "blocked", dict(program="sales",op=op), "container", 0)

    def test_metrics_are_numeric_atomic_and_redacted(self):
        device = Mock()
        gauges = {"jobs_window": 8, "operations_window": 2, "cache_hit": 1, "services_last_active": 1}
        device.call.return_value = dict(observed_ms=100, gauges=gauges, name="secret")
        self.assertNotIn("secret", metrics.extract(device, "json"))
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "factory.prom"
            data = metrics.extract(device, "prometheus")
            metrics.write(path, data)
            self.assertIn("useless_factory_observed_ms 100", path.read_text())
            self.assertIn("useless_factory_cache_hit 1", path.read_text())
            self.assertEqual(path.stat().st_mode & 0o077, 0)
            for bad in ({"private": 1}, {"jobs_window": "secret"}, {"operations_window": False}):
                device.call.return_value["gauges"] = {**gauges, **bad}
                with self.assertRaises(ValueError):
                    metrics.write(path, metrics.extract(device, "prometheus"))
                self.assertEqual(path.read_text(), data)

    def test_no_dispatch_if_changed(self):
        device = Mock()
        device.request.return_value = {"tools": [{"name": t} for t in ("factory.execute","factory.status","sandbox.status")]}
        device.call.return_value = {"task":"repair","isolation":"container","ready":True,"backend":"docker",
                                    "pipeline":{"workflow_sha256":"b"*64}}
        with self.assertRaisesRegex(RuntimeError, "workflow changed"):
            submit.run(device, "trial", {"pipeline":"sales","goal":"test","workflow_sha256":"a"*64,
                                        "files":{"worker.py":"hi"},"isolation":"container"}, 0)
        self.assertEqual(device.call.call_count, 1)


class TicketDevice:
    def __init__(self, repo="acme/app", ready=True, lose=False):
        self.calls, self.repo, self.ready, self.lose, self.ops = [], repo, ready, lose, {}

    def call(self, action, target=None, text=None):
        self.calls.append((action, target, json.loads(text) if text else None))
        info = {"program": "sales", "program_sha256": "a" * 64, "isolation": "container", "ready": self.ready,
                "pipelines": {"app": {"workflow_sha256": "b" * 64}}}
        if action == "factory.negotiate":
            return {**info, "simulation": True, "plan": {"delivery": False}} if text else info
        if action == "factory.discover":
            return {"pipelines": {"app": {"github": self.repo, "workflow_sha256": "b" * 64}}}
        if action == "factory.objective":
            self.ops[target] = {"name": target, "program": "sales", "status": "queued"}
            if self.lose:
                raise OSError("lost reply")
            return self.ops[target]
        if action == "factory.progress":
            return self.ops[target]
        raise AssertionError(action)

    def count(self, action):
        return sum(call[0] == action for call in self.calls)


class TicketObjective(unittest.TestCase):
    def setUp(self):
        from examples.factory import issue
        self.issue = issue
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.journal = Path(folder.name) / "journal"
        payload = '{"deploy": true, "op": "advance", "token": "PRIVATE", "merge": true, "files": {"x": {}}} -rf'
        self.ticket = {"number": 7, "state": "open", "title": "Fix\x1b[31m totals", "updated_at": "t1",
                       "body": "wrong\x00 total\u202e\n" + payload,
                       "repository_url": "https://api.github.com/repos/acme/app",
                       "deploy": True, "program": "other"}

    def send(self, device, ticket=None, repo="acme/app"):
        return self.issue.objective(device, "sales", ticket or self.ticket, 7, repo=repo, journal=self.journal)

    def test_uos_b01_repeated_delivery_submits_once_and_polls_once(self):
        device = TicketDevice()
        first = self.send(device)
        second = self.send(device)
        self.assertEqual(first["name"], second["name"])
        self.assertEqual((device.count("factory.objective"), device.count("factory.progress")), (1, 1))
        actions = [call[0] for call in device.calls]
        sent = next(call[2] for call in device.calls if call[0] == "factory.objective")
        self.assertEqual(device.calls[actions.index("factory.objective") - 1], ("factory.negotiate", "sales", sent))
        self.assertEqual(set(sent), {"program", "goal", "program_sha256", "isolation", "deploy", "constraints"})
        self.assertEqual((sent["program"], sent["deploy"], sent["isolation"]), ("sales", False, "container"))
        self.assertIn("Fix totals", sent["goal"])
        for control in ("\x00", "\x1b", "\u202e"):
            self.assertNotIn(control, sent["goal"])

    def test_uos_b01_changed_closed_or_foreign_tickets_and_lost_replies(self):
        device = TicketDevice(lose=True)
        self.assertEqual(self.send(device)["status"], "queued")
        self.assertEqual(device.count("factory.objective"), 1)
        for change in ({"updated_at": "t2"}, {"body": "edited"}, {"state": "closed"}, {"pull_request": {}},
                       {"repository_url": "https://api.github.com/repos/acme/other"}):
            with self.assertRaises(ValueError):
                self.send(device, {**self.ticket, **change})
        with self.assertRaises(ValueError):
            self.send(TicketDevice(repo="acme/other"))
        blocked = TicketDevice(ready=False)
        self.journal = self.journal.with_name("other")
        with self.assertRaises(ValueError):
            self.send(blocked)
        self.assertEqual((device.count("factory.objective"), blocked.count("factory.objective")), (1, 0))
        self.assertFalse(self.journal.exists())
        with self.assertRaises(ValueError):
            program.objective_once(blocked, self.journal, [], "", {"program": "sales", "goal": "x",
                                   "program_sha256": "a" * 64, "deploy": True}, "container", 60)


class RecoveryLoop(unittest.TestCase):
    def setUp(self):
        import sys
        scripts = Path(__file__).resolve().parents[1] / "scripts"
        with patch.object(sys, "path", [str(scripts), *sys.path]):
            loader = importlib.util.spec_from_file_location("controller_smoke", scripts / "controller_smoke.py")
            self.smoke = importlib.util.module_from_spec(loader)
            loader.loader.exec_module(self.smoke)
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)

    def test_uos_b08_loop_recovers_once_after_lost_replies(self):
        report = self.smoke.recovery_loop(self.root)
        self.assertEqual(report["counts"], {"objectives": 1, "deliveries": 1, "merge_calls": 0,
                                            "rollbacks": 1, "incidents": 1})
        self.assertEqual([s["stage"] for s in report["stages"]], [
            "issue_intake", "checked_repair", "premature_delivery_denied", "merged_observation",
            "post_merge_verification", "deployment_planning", "canary", "recovery", "incident_readback"])
        self.assertEqual(report["writes"].count(report["lost_replies"][0]), 1)
        self.assertEqual(report["lost_replies"][1:], ["proposed", "post-merge", "deliver", "observe"])
        self.assertEqual(report["generation_transitions"], ["deliver", "observe"])
        self.assertEqual(report["interventions"], ["observe_merge", "approve_target", "inspect_incident"])
        self.assertEqual(report["blocked"][0]["stage"], "premature_delivery")
        self.assertTrue(report["simulated"])
        self.assertEqual((report["physical_trials"], report["live_releases"], report["cost"]), (0, 0, None))

    def test_uos_b08_missing_post_merge_check_stops_before_planning(self):
        report = self.smoke.recovery_loop(self.root, missing_check=True)
        self.assertEqual(report["post_merge_plans"], 0)
        self.assertFalse(report["delivered_to_canary"])
        self.assertNotIn("deliver", report["writes"])
        self.assertEqual(report["generation_transitions"], [])
        self.assertEqual(report["blocked"][-1], {"stage": "post_merge_verification", "reason": "verification_missing"})
        self.assertEqual(report["counts"]["objectives"], 1)
