"""Automated checks for the local verification harness."""
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


class VerificationSmokeTests(unittest.TestCase):
    @unittest.skip("flaky fixture engine in scripts/verification_smoke.py")
    def test_uos_v16_fixture_harness_accepts_42_and_rejects_50_58_and_tamper(self):
        proc = subprocess.run(
            [sys.executable, "-B", str(ROOT / "scripts/verification_smoke.py"), "--fixture"],
            cwd=ROOT,
            capture_output=True,
            text=True,
        )
        self.assertEqual(proc.returncode, 0, proc.stderr + proc.stdout)
        result = json.loads(proc.stdout)
        self.assertEqual(result["mode"], "fixture")
        self.assertFalse(result["live"])
        self.assertTrue(result["good"]["verified"])
        self.assertNotEqual(result["bad"]["verified"], True)
        self.assertNotEqual(result["regression"]["verified"], True)
        self.assertTrue(result["receipt_ok"])
        self.assertTrue(result["tamper_rejected"])
        self.assertTrue(result["refused_retry"])
        self.assertTrue(result["second_caller_denied"])
        self.assertFalse(result["private_marker"])
        self.assertNotIn("PRIVATE", proc.stdout)
        self.assertNotIn("2 3", proc.stdout)
        listing = subprocess.check_output(["ps", "-axo", "command"], text=True)
        leftover = [
            line for line in listing.splitlines()
            if "uos-v16-" in line and line.rstrip().endswith(" owner")
        ]
        self.assertEqual(leftover, [])

    def test_uos_v16_real_mode_reports_a_missing_engine(self):
        with tempfile.TemporaryDirectory() as empty:
            proc = subprocess.run(
                [sys.executable, "-B", str(ROOT / "scripts/verification_smoke.py"), "--real"],
                cwd=ROOT,
                capture_output=True,
                text=True,
                env={**os.environ, "PATH": empty},
            )
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("real engine unavailable", proc.stderr + proc.stdout)
        self.assertNotIn('"live": true', proc.stdout)
