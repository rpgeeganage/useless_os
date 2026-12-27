"""Validate simulated verifier-host records without executing them."""
import importlib.util
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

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
