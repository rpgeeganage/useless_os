"""Controller, readiness and recovery checks without a runtime or network."""
import contextlib
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import Mock, patch
import zipfile

from examples.factory import pool, release, regression, submit
from scripts import agent_setup


ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("survey", ROOT / "src/factory/managed/survey.py")
survey = importlib.util.module_from_spec(spec)
spec.loader.exec_module(survey)


class Preparation(unittest.TestCase):
    def test_conformance_repair_has_its_declared_offline_dependency(self):
        with patch.object(sys, "path", [str(ROOT / "scripts"), *sys.path]):
            from scripts import workflow_smoke
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            factory = root / "factory"
            cache = workflow_smoke.stage_dependency(root, factory)
            self.assertEqual(survey.resolve(root, cache, False),
                             ([{"pin": "example==1.2.3", "state": "cached"}], []))
            digest = cache["example==1.2.3"]
            data = (factory / "wheels" / (digest + ".whl")).read_bytes()
            self.assertEqual(hashlib.sha256(data).hexdigest(), digest)
            survey.unpack(root, data, "example==1.2.3")
            self.assertTrue((root / "example.py").is_file())

    def test_skill_is_only_a_hint_and_subprojects_are_bounded(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "SKILL.md").write_text("---\nname: example\nrun: deploy\n---\nuntrusted content")
            for i in range(15):
                sub = root / f"app{i}"
                sub.mkdir()
                (sub / "go.mod").touch()
            plan = survey.survey(root, None, {})
            self.assertEqual(plan["skill"]["name"], "example")
            self.assertNotIn("deploy", str(plan))
            self.assertFalse(plan["ready"])
            self.assertEqual(len(plan["projects"]), 12)
            (root / "SKILL.md").write_text("---\nname: ../../other\n---")
            self.assertEqual(survey.skill_hint(root)["state"], "invalid_header")

    def test_nested_candidates_and_worker_adaptation(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for name in ("apps/backend/cart", "node_modules/other", "deep/d/e/f"):
                entry = root / name / "app.py"
                entry.parent.mkdir(parents=True)
                entry.write_text("raise RuntimeError('never imported')")
            self.assertEqual(survey.survey(root, None, {})["projects"],
                             [{"subdir": "apps/backend/cart", "builders": ["python"]}])
            plan = survey.survey(root/"apps/backend/cart", None, {})
            self.assertFalse(plan["ready"])
            self.assertEqual(plan["adaptation"]["template"], "python-worker")
            self.assertEqual(plan["adaptation"]["possible_inputs"], ["app.py"])
            self.assertIn("worker.py", plan["adaptation"]["required"])

    def test_read_only_and_missing_builder(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.assertEqual(survey.survey(root, None, {})["blocked"], ["unsupported_project"])
            (root / "worker.py").write_text("raise RuntimeError('must not import')")
            (root / "test.py").write_text("raise RuntimeError('must not import')")
            (root / "package.json").touch()
            self.assertEqual(survey.survey(root, None, {})["blocked"], ["choose_builder"])
            self.assertTrue(survey.survey(root, "python", {})["ready"])
            cargo = survey.survey(root, "rust", {})
            self.assertFalse(cargo["ready"])
            self.assertIn("Cargo.lock", cargo["missing_files"])
            with patch.object(survey.shutil, "which", return_value=None):
                self.assertIn("missing_toolchain", survey.survey(root, "python", {})["blocked"])

    def test_unavailable_or_ambiguous_requirements_block_preparation(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for body, reason in [("a==2\na==3", "conflicting_versions"), ("-e .", "unsupported_requirement"),
                                 ("missing_fixture==0", "missing_dependency")]:
                (root / "requirements.txt").write_text(body)
                self.assertIn(reason, survey.resolve(root, {}, False)[1])

    def test_wheels_cannot_escape_or_replace_project_files(self):
        for name in ("../bad", "worker.py", "inject.pth", "x.data/file", "/tmp/bad"):
            raw = io.BytesIO()
            with zipfile.ZipFile(raw, "w") as wheel:
                wheel.writestr("dep.dist-info/METADATA", "Name: dep\nVersion: 1\n")
                wheel.writestr("dep.dist-info/WHEEL", "Tag: py3-none-any\nRoot-Is-Purelib: true\n")
                wheel.writestr(name, "no")
            with tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                (root / "worker.py").write_text("ok")
                with self.assertRaises((FileExistsError, ValueError)):
                    survey.unpack(root, raw.getvalue(), "dep==1")
                self.assertEqual((root / "worker.py").read_text(), "ok")

    def test_public_examples_are_data(self):
        code = regression.generate([{"input": 'x")\nraise Exception()', "expect": "λ"}])
        compile(code["test_generated.py"], "test_generated.py", "exec")
        for examples in ([], [{"input": "", "expect": "", "shell": True}], [{"input": 3}]):
            with self.assertRaises(ValueError):
                regression.generate(examples)

    def test_route_contract(self):
        self.assertEqual(submit.route({"repo": "local:app"}), ("factory.prepare", "prepare"))
        self.assertEqual(submit.ISOLATION["gvisor"], "gvisor")
        device = Mock()
        device.call.return_value = dict(task="sandbox", isolation="gvisor", backend="docker", ready=True)
        with self.assertRaises(RuntimeError):
            submit.onboard(device, "sandbox", "gvisor")


class Controller(unittest.TestCase):
    def setUp(self):
        self.stack = contextlib.ExitStack()
        self.addCleanup(self.stack.close)
        self.root = Path(self.stack.enter_context(tempfile.TemporaryDirectory()))
        self.db = self.stack.enter_context(contextlib.closing(pool.database(self.root)))
        self.stack.enter_context(patch.object(pool, "pairing", side_effect=lambda key: (key, "pin")))
        self.device = Mock()
        self.stack.enter_context(patch.object(pool, "connect", return_value=self.device))
        self.job = {"isolation": "container", "python": "print(8)", "expect": "8"}
        self.report = dict(name="trial", tool="sandbox.run", backend="docker", isolation="container",
                           status="completed", cleanup="clear", verified=True, output="secret")

    def enqueue(self):
        return pool.enqueue(self.db, "trial", "project", ["a", "b"], self.job, recover=True)

    def test_priority_aging_and_fairness(self):
        def job(name, project, priority=1, created=900):
            return dict(name=name, project=project, priority=priority, created=created)
        rows = [job("a", "alpha"), job("b", "alpha"), job("c", "cat"), job("d", "delta", 0, 0)]
        self.assertEqual([r["name"] for r in pool.ranked(rows, {}, 900)], list("dacb"))
        self.assertEqual(pool.simulate()["placements"], dict(small="edge", reserved=None,
                         urgent="server", missing_microvm=None, outage=None, reconnected="server"))

    def test_uncertain_send_polls_only_the_original_and_prunes_payload(self):
        self.enqueue()
        self.device.call.return_value = {"jobs": []}
        with patch.object(submit, "onboard", return_value=dict(
                blocked=[], ready=True, tier="large", parallel_jobs=1, backend="docker")), \
                patch.object(submit, "run", side_effect=OSError()) as send:
            pool.tick(self.db)
            self.assertEqual(self.enqueue()["state"], "unknown")
            self.device.call.return_value = self.report
            pool.tick(self.db)
            self.assertEqual(self.enqueue()["state"], "unknown")
            self.device.call.return_value = {**self.report, "request_matches": True}
            pool.tick(self.db)
            self.assertEqual(send.call_count, 1)
            request = self.device.call.call_args
            self.assertEqual(request.args, ("factory.status",))
            self.assertEqual(json.loads(request.kwargs["text"]), self.job)
        self.assertEqual(self.enqueue()["state"], "completed")
        self.assertNotIn("secret", json.dumps(pool.snapshot(self.db)))
        self.assertIsNone(self.db.execute("SELECT request FROM jobs").fetchone()[0])
        self.db.execute("UPDATE jobs SET updated=1")
        self.assertEqual(pool.maintenance(self.db, self.root)["stale_results"], 1)
        self.assertEqual(pool.maintenance(self.db, self.root, True)["pruned"], 1)
        self.assertEqual(self.enqueue()["state"], "completed")
        self.job["expect"] = "9"
        with self.assertRaises(ValueError):
            self.enqueue()

    def test_failover_after_restart_requires_continuous_loss_and_matching_device(self):
        pool.enqueue(self.db, "trial", "project", ["a", "b"], self.job, failover_after=30)
        other = Mock()
        other.call.return_value = {"jobs": []}
        self.device.call.return_value = {"jobs": []}
        info = dict(blocked=[], ready=True, tier="large", parallel_jobs=1, backend="docker")
        with patch.object(pool, "connect", side_effect=lambda key, pin: self.device if key=="a" else other), \
                patch.object(submit, "onboard", return_value=info), \
                patch.object(submit, "run", side_effect=[dict(self.report, status="running"), self.report]) as send, \
                patch.object(pool.time, "time", return_value=10) as clock:
            pool.tick(self.db)
            self.device.call.side_effect = TimeoutError()
            pool.tick(self.db)
            self.db.close()
            db = self.stack.enter_context(contextlib.closing(pool.database(self.root)))
            clock.return_value = 39
            pool.tick(db)
            self.assertEqual(send.call_count, 1)
            clock.return_value = 40
            info["backend"] = "kata"
            pool.tick(db)
            self.assertEqual(send.call_count, 1)
            info["backend"] = "docker"
            pool.tick(db)
            row = pool.snapshot(db)["jobs"][0]
            self.assertEqual((row["owner"], row["state"], row["previous_owners"]), ("b", "completed", ["a"]))
            self.assertEqual(send.call_count, 2)
            self.assertIs(send.call_args.args[0], other)

    def test_failover_excludes_unknown_writes_and_unverified_profiles(self):
        self.assertTrue(pool.repeatable(dict(self.job, input="data", tests="test")))
        self.assertTrue(pool.repeatable(dict(repo="local:demo", revision="a"*40, isolation="gvisor")))
        self.assertTrue(pool.repeatable(dict(source={"archive_sha256":"b"*64}, task="check", expect="ok", isolation="microvm")))
        for body in ({"python": "print(1)"}, {"goal": "fix", "expect": "1"},
                     {"repo": "local:demo", "revision": "main"}, {"source": {}, "expect": "1"},
                     {"python": "print(1)", "expect": "1", "deploy": True}):
            with self.assertRaises(ValueError):
                pool.enqueue(self.db, "trial", "project", ["a", "b"], dict(body, isolation="container"), failover_after=30)
        with self.assertRaises(ValueError):
            pool.enqueue(self.db, "trial", "project", ["a", "a"], self.job, failover_after=30)
        pool.enqueue(self.db, "trial", "project", ["a", "b"], self.job, failover_after=30)
        self.db.execute("UPDATE jobs SET owner='a', backend='docker',state='running'")
        self.db.execute("UPDATE failover SET since=1")
        self.device.call.return_value = dict(self.report, isolation="gateway")
        pool.tick(self.db)
        row = pool.snapshot(self.db)["jobs"][0]
        self.assertEqual(row["owner"], "a")
        self.assertIsNone(row["unavailable_since"])

    def test_withdraw_only_before_dispatch(self):
        self.enqueue()
        self.assertEqual(pool.withdraw(self.db, "trial")["state"], "withdrawn")
        self.assertEqual(self.enqueue()["state"], "withdrawn")
        with self.assertRaises(ValueError):
            pool.withdraw(self.db, "trial")

    def test_only_one_recovery_attempt(self):
        self.enqueue()
        self.db.execute("UPDATE jobs SET owner='a', backend='docker',state='running'")
        self.report.update(request_matches=True, status="interrupted", resumable=True, cleanup="unknown",
                           tool="factory.execute", verified=None, pipeline="repair", workflow_sha256="a"*64)
        self.db.execute("UPDATE jobs SET request=?", (json.dumps({"pipeline": "repair", "isolation": "container", "workflow_sha256":"a"*64}),))
        self.device.call.return_value = self.report
        for _ in range(3):
            pool.tick(self.db)
        self.assertEqual([c.args[0] for c in self.device.call.call_args_list],
                         ["factory.status", "factory.resume", "factory.status"])
        self.assertEqual(pool.snapshot(self.db)["jobs"][0]["state"], "interrupted")

    def test_composition_is_read_only(self):
        with patch.object(submit, "onboard", return_value={"ready": True, "blocked": []}):
            plan = pool.compose(self.device, ["repair", "build", "evidence"], "container", "demo")
        self.assertFalse(plan["submitted"])
        self.assertEqual([s["task"] for s in plan["steps"]], ["prepare", "repair", "build", "evidence"])
        self.device.call.assert_not_called()

    def test_health_rollback_requires_a_confirmed_failure_and_healthy_previous(self):
        path = self.root / "service.active.json"
        state = {"current": {"digest": "new"}, "previous": {"digest": "old"}}
        agent_setup.save(path, state)
        fail, ok = {"healthy": False, "job": "bad"}, {"healthy": True, "job": "ok"}
        with patch.object(release, "config", return_value={"health": {}}), \
                patch.object(release, "run", side_effect=[OSError(), fail, fail, fail, ok]):
            with self.assertRaises(OSError):
                release.operate(self.root, "service", "check")
            self.assertEqual(json.loads(path.read_bytes()), state)
            self.assertFalse(release.operate(self.root, "service", "check")["healthy"])
            self.assertEqual(json.loads(path.read_bytes()), state)
            result = release.operate(self.root, "service", "check")
            self.assertEqual(result["current"], "old")
            self.assertEqual(result["operation"], "rollback")

    def test_bind_pins_profiles_and_rejects_overrides(self):
        cfg = dict(source="a", destination="b", public_key="1"*64, source_isolation="container",
                   isolation="gvisor", pipeline="app", scope_sha256="2"*64, workflow_sha256="3"*64,
                   health={"input": "3", "expect": "3"})
        with self.assertRaises(ValueError):
            release.bind(self.root, "demo", {**cfg, "health": {**cfg["health"], "python": "print(3)"}})
        release.bind(self.root, "demo", cfg)
        self.assertEqual(release.config(self.root, "demo")["destination_pin"], ["b", "pin"])
        with self.assertRaises(ValueError):
            release.bind(self.root, "demo", cfg)
        with patch.object(pool, "pairing", return_value=("a", "changed")), self.assertRaises(ValueError):
            release.config(self.root, "demo")

    def test_target_rejects_wrong_scope_or_worker_even_with_valid_signature(self):
        cfg = dict(public_key="key", source_isolation="container", pipeline="p",
                   scope_sha256="a", workflow_sha256="b")
        receipt = {**cfg, "signature_verified": True, "artifact_sha256": "digest",
                   "isolation": "container", "worker_sha256": hashlib.sha256(b"source").hexdigest()}
        package = {"job": "job", "digest": "digest", "packet": {"files": {"worker.py": "source"},
                   "sbom": {"metadata": {"component": {"name": "worker.py"}}}}}
        with patch.object(release.subprocess, "run", return_value=Mock(returncode=0, stdout=json.dumps(receipt))):
            self.assertEqual(release.verify(cfg, package), "source")
            with self.assertRaises(ValueError):
                release.verify({**cfg, "scope_sha256": "other"}, package)
            package["packet"]["files"]["helper.py"] = "other"
            with self.assertRaises(ValueError):
                release.verify(cfg, package)
