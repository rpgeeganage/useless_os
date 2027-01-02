"""Validate simulated verifier-host records without executing them."""
import importlib.util
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location(
    "check_verification_run", ROOT / "scripts" / "check_verification_run.py"
)
checker = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(checker)

STAGES = (
    "onboarding",
    "isolation",
    "failure-gate",
    "lifecycle",
    "repair-recovery-evidence",
    "five-builders",
)


def record(**overrides):
    data = {
        "backend": "docker",
        "suite": "full",
        "passed": True,
        "image_id": "sha256:" + "11" * 32,
        "checks": [
            {"name": "onboarding", "passed": True, "cleanup": "clear"},
            *[{"name": name, "passed": True} for name in STAGES[1:]],
        ],
    }
    data.update(overrides)
    return data


def manifest(**overrides):
    data = {
        "os": "linux",
        "architecture": "x86_64",
        "revision": "a" * 40,
        "image_id": "sha256:" + "11" * 32,
        "backend": "docker",
        "daemon": "rootless",
        "account_separation": "engine-account",
        "simulated": True,
        "container_uid": "1000",
    }
    data.update(overrides)
    return data


class ConformanceImageTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        with patch.object(sys, "path", [str(ROOT / "scripts"), *sys.path]):
            from scripts import runtime_conformance
        cls.runner = runtime_conformance

    def setUp(self):
        self.options = SimpleNamespace(binary=ROOT / "useless", verifier=ROOT / "verify",
                                       backend="docker", gateway="/run/user/1000/docker.sock",
                                       image="worker:local", suite="full", trials=1, verbose=False)
        self.image = manifest()["image_id"]

    def test_each_stage_uses_the_observed_image_and_the_selected_socket(self):
        onboarding = {"fixture_to_result_ms": 10, "cleanup": "clear"}
        with patch.object(self.runner.shutil, "which", return_value="/bin/docker"), \
                patch.object(subprocess, "check_output", return_value=self.image + "\n") as inspect, \
                patch.object(self.runner, "first_run", return_value=onboarding) as first, \
                patch.object(subprocess, "run", return_value=SimpleNamespace(returncode=0)) as stage:
            report = self.runner.run_suite(self.options)
        self.assertEqual(checker.validate(report, manifest())["limitation"], "schema_only")
        self.assertEqual(inspect.call_count, len(STAGES))
        for call in inspect.call_args_list:
            self.assertEqual(call.args[0][1:3], ["--host", "unix://" + self.options.gateway])
            self.assertEqual(call.args[0][-1], self.options.image)
            self.assertEqual(set(call.kwargs["env"]), {"DOCKER_CONFIG", "PATH"})
        first.assert_called_once_with(self.options, self.image)
        self.assertEqual(stage.call_count, len(STAGES) - 1)
        for call in stage.call_args_list:
            self.assertEqual(call.args[0][-2:], ["--image", self.image])
        self.assertEqual([row["image_id"] for row in report["checks"]], [self.image] * len(STAGES))
        report["checks"][2]["image_id"] = "sha256:" + "22" * 32
        with self.assertRaisesRegex(checker.RecordError, "changed_image"):
            checker.validate(report, manifest())
        del report["checks"][2]["image_id"]
        self.assertEqual(checker.validate(report, manifest())["limitation"], "image_id_unobserved")

    def test_tag_drift_stops_before_the_next_job(self):
        other = "sha256:" + "22" * 32
        for backend in ("docker", "gvisor", "kata"):
            self.options.backend = backend
            with self.subTest(backend=backend), \
                    patch.object(self.runner, "local_image_id", side_effect=[self.image, other]), \
                    patch.object(self.runner, "first_run", return_value={"fixture_to_result_ms": 5}), \
                    patch.object(subprocess, "run") as stage:
                report = self.runner.run_suite(self.options)
                stage.assert_not_called()
                self.assertFalse(report["passed"])
                self.assertEqual(report["image_id"], self.image)
                self.assertEqual(report["checks"][-1]["error"], "changed_image")

    def test_no_fabricated_id_for_failed_inspection_or_remote_gateway(self):
        with patch.object(self.runner.shutil, "which", return_value="/bin/docker"), \
                patch.object(subprocess, "check_output", return_value="worker:local"), \
                patch.object(self.runner, "first_run") as first:
            report = self.runner.run_suite(self.options)
            first.assert_not_called()
        self.assertNotIn("image_id", report)
        self.assertEqual(report["checks"][0]["error"], "invalid_image_identity")
        self.options.backend, self.options.suite = "openshell", "first-run"
        with patch.object(self.runner, "local_image_id") as inspect, \
                patch.object(self.runner, "first_run", return_value={"fixture_to_result_ms": 1}) as first:
            report = self.runner.run_suite(self.options)
            inspect.assert_not_called()
            first.assert_called_once_with(self.options, self.options.image)
        self.assertTrue(report["passed"])
        self.assertNotIn("image_id", report)


class VerificationRunTests(unittest.TestCase):
    def test_uos_h08_x86_full_simulated_record_passes_schema_only(self):
        report = checker.validate(record(), manifest())
        self.assertTrue(report["schema_ok"])
        self.assertFalse(report["qualified"])
        self.assertTrue(report["simulated"])
        self.assertEqual(report["reason"], "schema_only")
        doc = (ROOT / "docs" / "VERIFIER_HOST.md").read_text()
        self.assertIn("simulated", doc)
        self.assertIn("python3 -B scripts/check_verification_run.py RECORD MANIFEST", doc)
        self.assertFalse((ROOT / "docs" / "validation" / "verifier-host.json").exists())

    def test_uos_h08_rejects_arm_subset_duplicate_cleanup_and_image_change(self):
        with self.assertRaises(checker.RecordError) as arm:
            checker.validate(record(), manifest(architecture="arm64"))
        self.assertEqual(arm.exception.code, "unsupported_host")
        with self.assertRaises(checker.RecordError) as subset:
            checker.validate(record(suite="standard"), manifest())
        self.assertEqual(subset.exception.code, "subset_or_backend_mismatch")
        dup = record()
        dup["checks"].append({"name": "onboarding", "passed": True, "cleanup": "clear"})
        with self.assertRaises(checker.RecordError) as duplicate:
            checker.validate(dup, manifest())
        self.assertEqual(duplicate.exception.code, "duplicate_stage")
        missing = record()
        missing["checks"][0]["cleanup"] = "unknown"
        with self.assertRaises(checker.RecordError) as cleanup:
            checker.validate(missing, manifest())
        self.assertEqual(cleanup.exception.code, "missing_cleanup")
        with self.assertRaises(checker.RecordError) as image:
            checker.validate(record(image_id="sha256:" + "22" * 32), manifest())
        self.assertEqual(image.exception.code, "changed_image")
        with self.assertRaises(checker.RecordError) as uid:
            checker.validate(record(), manifest(account_separation="1000"))
        self.assertEqual(uid.exception.code, "uid_is_not_separation")
        with tempfile.TemporaryDirectory() as tmp:
            rec = Path(tmp) / "record.json"
            man = Path(tmp) / "manifest.json"
            rec.write_text(json.dumps(record()))
            man.write_text(json.dumps(manifest(architecture="arm64")))
            result = subprocess.run(
                [sys.executable, "-B", str(ROOT / "scripts" / "check_verification_run.py"),
                 str(rec), str(man)],
                capture_output=True, text=True, check=False,
            )
        self.assertEqual(result.returncode, 2)
        self.assertIn("unsupported_host", result.stderr)
        source = (ROOT / "scripts" / "check_verification_run.py").read_text()
        self.assertNotIn("subprocess", source)
        self.assertNotIn("docs/validation", source)

    def test_uos_h08_labels_daemon_revision_stages_and_missing_image(self):
        with self.assertRaisesRegex(checker.RecordError, "invalid_simulated_label"):
            checker.validate(record(), manifest(simulated=1))
        real = checker.validate(record(), manifest(simulated=False))
        self.assertTrue(real["schema_ok"])
        self.assertFalse(real["qualified"])
        self.assertFalse(real["simulated"])
        with self.assertRaises(checker.RecordError) as daemon:
            checker.validate(record(), manifest(daemon=""))
        self.assertEqual(daemon.exception.code, "empty_daemon")
        with self.assertRaises(checker.RecordError) as revision:
            checker.validate(record(), manifest(revision="Z" * 40))
        self.assertEqual(revision.exception.code, "invalid_revision")
        bad = record()
        bad["checks"][1] = "isolation"
        with self.assertRaises(checker.RecordError) as stage:
            checker.validate(bad, manifest())
        self.assertEqual(stage.exception.code, "malformed_stage")
        missing = record()
        del missing["image_id"]
        report = checker.validate(missing, manifest())
        self.assertTrue(report["schema_ok"])
        self.assertFalse(report["qualified"])
        self.assertEqual(report["limitation"], "image_id_unobserved")
        with self.assertRaises(checker.RecordError) as image:
            checker.validate(record(), manifest(image_id=""))
        self.assertEqual(image.exception.code, "missing_image")
        doc = (ROOT / "docs" / "VERIFIER_HOST.md").read_text()
        self.assertIn("image_id_unobserved", doc)
        with tempfile.TemporaryDirectory() as tmp:
            rec = Path(tmp) / "record.json"
            man = Path(tmp) / "manifest.json"
            rec.write_text("{")
            man.write_text(json.dumps(manifest()))
            result = subprocess.run(
                [sys.executable, "-B", str(ROOT / "scripts" / "check_verification_run.py"),
                 str(rec), str(man)],
                capture_output=True, text=True, check=False,
            )
        self.assertEqual(result.returncode, 2)
        self.assertIn("invalid_record", result.stderr)
        self.assertNotIn("Traceback", result.stderr)
