import json
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

from examples.factory import health, maintenance, provision, scaffold


class Health(unittest.TestCase):
    def setUp(self):
        self.db = sqlite3.connect(":memory:", isolation_level=None)
        self.addCleanup(self.db.close)
        self.config = {"queue_p95_ms": {"minutes": 3, "max": 500, "passPercent": 80}}
        self.now = health.MINUTE*5000

    def sample(self, offset, value):
        stamp = self.now + offset * health.MINUTE
        gauges = {"queue_p95_ms": value} if value is not None else {}
        health.record(self.db, {"observed_ms": stamp, "gauges": gauges}, stamp)
        return health.evaluate(self.db, self.config, stamp)

    def test_dedup_gaps_breach_recovery_and_clock(self):
        self.assertFalse(self.sample(0, 1)["ready"])
        self.sample(0, 5)
        self.sample(2, 1000)
        self.assertFalse(self.sample(3, 100)["ready"])
        alert = self.sample(4, 200)
        self.assertEqual(alert["alerts"], ["queue_p95_ms"])
        self.assertIn("queue_p95_ms_alert 1", health.prometheus(alert))
        self.assertEqual(alert["targets"]["queue_p95_ms"]["change"], -800)
        self.assertTrue(self.sample(5, 1)["ready"])
        self.assertFalse(self.sample(6, None)["ready"])
        with self.assertRaises(ValueError):
            self.sample(1, 1)
        old = health.evaluate(self.db, self.config, self.now+10*health.MINUTE)
        self.assertEqual(old["targets"]["queue_p95_ms"]["status"], "stale")
        self.sample(1500, 1)
        self.assertEqual(self.db.execute("SELECT count(*) FROM history").fetchone()[0], 1)

    def test_bad_targets_rejected(self):
        for bad in ({}, {"private": {}}, {"cache_hit": {"minutes": 0, "min": 99, "passPercent": 100}},
                    {"cache_hit": {"minutes": 1, "min": True, "passPercent": 100}}):
            with self.assertRaises(ValueError):
                health.rules(bad)

    def test_cli_scopes_history_and_exports_only_gauges(self):
        with tempfile.TemporaryDirectory() as root, patch.object(health.pool, "private_root", return_value=Path(root)), \
                patch.object(health.pool, "pairing", return_value=("host", "secret")) as pair, \
                patch.object(health.pool, "connect") as device, patch.object(health.time, "time_ns", return_value=self.now*1000000):
            dest, rules = Path(root)/"targets.prom", Path(root)/"config.json"
            rules.write_text(json.dumps({"jobs_window": {"minutes": 1, "min": 1, "passPercent": 100}}))
            args = ["health", "sample", "--targets", str(rules), "--output", str(dest), "--format", "prometheus"]
            device.return_value.call.return_value = {"observed_ms": self.now, "gauges": {"jobs_window": 4, "operations_window": 2}}
            with patch.object(sys, "argv", args):
                self.assertEqual(health.main(), 0)
                self.assertNotIn("secret", dest.read_text())
                args[1] = "show"
                pair.return_value = ("host", "different")
                self.assertEqual(health.main(), 2)
                self.assertIn("jobs_window_unknown 1", dest.read_text())
                device.return_value.call.assert_called_once_with("factory.metrics")


class Starters(unittest.TestCase):
    def test_templates_and_owner_files(self):
        digest = "a"*64
        report = {"status": "completed", "verified": True, "cleanup": "clear", "source_sha256": digest,
                  "backend": "docker", "isolation": "container", "preparation": {"builder": "python", "ready": True, "blocked": [],
                  "inventory": {"sources": {}}, "editable": ["worker.py"], "source_sha256": digest,
                  "source": {"backend": "docker", "archive_sha256": digest, "build": "python"},
                  "onboarding": {"isolation": "container", "template_draft": {"agents": {"builder": "untrusted"}}}}}
        for kind in scaffold.KINDS:
            with self.subTest(kind=kind), tempfile.TemporaryDirectory() as folder:
                path = Path(folder)
                scaffold.create(path/"kit", kind, "demo")
                with self.assertRaises(FileExistsError):
                    scaffold.create(path/"kit", kind, "demo")
                with self.assertRaises(ValueError):
                    scaffold.draft(path/"owner", "demo", report, "b"*64, kind)
                scaffold.draft(path/"owner", "demo", report, digest, kind)
                self.assertNotIn("untrusted", (path/"owner/templates/demo.json").read_text())
                code = json.loads((path/"kit/proposal.json").read_text())["files"]["demo"]["worker.py"]
                for probe in json.loads((path/"owner/pipelines/demo/recipe.json").read_text())["holdouts"]:
                    result = subprocess.check_output([sys.executable, "-I", "-c", code], input=probe["input"], text=True)
                    self.assertEqual(result.strip(), probe["expect"])
                self.assertFalse((path/"owner/pipelines/demo/activation.json").exists())


class DependencyFix(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name).resolve()
        (self.root / "wheels").mkdir()
        wheels = {}
        for pin in ("alpha==2.0", "beta==2.0"):
            sha = provision.digest(pin.encode())
            (self.root / "wheels" / f"{sha}.whl").write_bytes(pin.encode())
            wheels[pin] = sha
        self.profile = {"wheels": wheels}
        self.locked = "alpha==1.0\nbeta==1.0\n"
        self.fixed = "alpha==2.0\nbeta==1.0\n"
        self.scanner = {"id": "scanner", "rules_sha256": "c" * 64}
        self.finding = {"id": "ADV-1", "package": "alpha==1.0", "blocking": True}
        self.scan = self.report(self.locked, [self.finding], 10)
        self.rescan = self.report(self.fixed, [], 20)
        self.pin = provision.digest(self.fixed.encode())
        self.acceptance = {"candidate_sha256": self.pin, "passed": True, "reviewer": "suite"}

    def report(self, manifest, findings, at):
        return {"scanner": "scanner", "rules_sha256": "c" * 64, "status": "completed", "scanned_at": at,
                "manifest_sha256": provision.digest(manifest.encode()), "findings": findings}

    def fix(self, **changes):
        args = {"scan": self.scan, "finding": "ADV-1", "rescan": self.rescan, "acceptance": self.acceptance}
        with patch.object(provision.Local, "call", side_effect=AssertionError("effect")) as effect:
            result = maintenance.dependency_fix(self.root, self.profile, self.locked, self.scanner, **{**args, **changes})
        self.assertEqual(effect.call_count, 0)
        self.assertIs(result["release"], False)
        self.assertNotIn("PRIVATE", json.dumps(result))
        return result

    def test_uos_b02_verified_candidate_is_review_only(self):
        result = self.fix()
        self.assertEqual(result["status"], "review_only")
        self.assertEqual(result["requirements.txt"], self.fixed)
        self.assertEqual(len(result["evidence"]), 3)
        other = self.fix(rescan={**self.rescan, "scanned_at": 21})
        self.assertNotEqual(result["binding_sha256"], other["binding_sha256"])

    def test_uos_b02_stale_skipped_or_regressing_scans_block(self):
        new = {"id": "ADV-2", "package": "alpha==2.0", "blocking": True}
        cases = [
            ("stale_scan", {"scan": {**self.scan, "manifest_sha256": "0" * 64}}),
            ("untrusted_scan", {"scan": {**self.scan, "scanner": "PRIVATE"}}),
            ("rescan_required", {"rescan": None}),
            ("untrusted_rescan", {"rescan": {**self.rescan, "status": "skipped"}}),
            ("untrusted_rescan", {"rescan": {**self.rescan, "rules_sha256": "d" * 64}}),
            ("stale_rescan", {"rescan": self.scan}),
            ("stale_rescan", {"rescan": self.report("alpha==2.0\nbeta==2.0\n", [], 20)}),
            ("finding_remains", {"rescan": self.report(self.fixed, [self.finding], 20)}),
            ("new_blocking_finding", {"rescan": self.report(self.fixed, [new], 20)}),
            ("acceptance_required", {"acceptance": None}),
            ("acceptance_required", {"acceptance": {**self.acceptance, "reviewer": "scanner"}}),
        ]
        for reason, change in cases:
            self.assertEqual(self.fix(**change)["reason"], reason)
        real = maintenance.updates
        def widened(profile, text):
            result = real(profile, text)
            if len(profile["wheels"]) == 1:
                result["requirements.txt"] = result["requirements.txt"].replace("beta==1.0", "beta==2.0")
            return result
        with patch.object(maintenance, "updates", widened):
            self.assertEqual(self.fix()["reason"], "unrelated_change")
        (self.root / "wheels" / f"{self.profile['wheels']['alpha==2.0']}.whl").write_bytes(b"tampered")
        self.assertEqual(self.fix()["reason"], "unapproved_inputs")


if __name__ == "__main__":
    unittest.main()
