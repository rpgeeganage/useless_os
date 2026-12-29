"""Automated checks for the local verification harness."""
import importlib.util
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location("verification_smoke", ROOT / "scripts/verification_smoke.py")
smoke = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(smoke)


class VerificationSmokeTests(unittest.TestCase):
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
        self.assertFalse(result["fifty_or_fifty_eight_passed"])
        for variant in ("bad", "unchanged", "regression"):
            self.assertIs(result[variant]["verified"], False)
        self.assertIsNot(result["lost"].get("verified"), True)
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

    def test_uos_a12_restore_rehearsal_keeps_identity_budget_and_revocation(self):
        result = smoke.rehearse_restore()
        self.assertEqual(result["interrupted"], "interrupted")
        self.assertEqual(result["partial"], "partial backup")
        self.assertEqual(result["torn"], "partial backup")
        self.assertEqual(result["identity"], "wrong identity")
        self.assertEqual(result["approval"], "missing approval")
        self.assertEqual(result["occupied"], "occupied home")
        for key in ("probe_untouched", "signer_separate", "private_backup", "worker_storage_empty",
                    "readback", "withdrawn_refused", "ledger_retained", "same_signer"):
            self.assertIs(result[key], True, key)
        self.assertIs(result["stranger_readback"], False)
        self.assertEqual(result["pending"], ["refund-pending"])
        self.assertEqual(result["reissued"], 0)
        self.assertEqual((result["duplicate_status"], result["exhausted"]), ("failed", "failed"))
        self.assertEqual((result["keeper_code"], result["revoked_code"]), (200, 401))
        self.assertNotIn("fixture-pass", json.dumps(result))

    def test_uos_a12_backup_requires_stopped_home_and_exact_contents(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            home = root / "home"
            smoke.private_write(home / smoke.SIGNER, b"\x01" * 32)
            smoke.private_write(home / smoke.STATE / "change-17.json", b"{}")
            smoke.private_write(home / smoke.LEDGER, b'{"attempts":[]}')
            smoke.private_write(home / "owner.pid", b"1")
            with self.assertRaisesRegex(smoke.RestoreRefused, "running"):
                smoke.backup(home, root / "backup", root / "key")
            (home / "owner.pid").unlink()
            trust = smoke.backup(home, root / "backup", root / "key")
            stale = {**trust, "approvals": {f"{smoke.STATE}/change-17.json": "0" * 64}}
            with self.assertRaisesRegex(smoke.RestoreRefused, "missing approval"):
                smoke.restore(root / "backup", root / "fresh", root / "key", stale)
            with self.assertRaisesRegex(smoke.RestoreRefused, "wrong identity"):
                smoke.restore(root / "backup", root / "fresh", root / "absent", trust)
            self.assertFalse((root / "fresh").exists())
            smoke.restore(root / "backup", root / "fresh", root / "key", trust)
            restored = root / "fresh" / smoke.SIGNER
            self.assertEqual(restored.read_bytes(), b"\x01" * 32)
            self.assertEqual(restored.stat().st_mode & 0o077, 0)
            with self.assertRaisesRegex(smoke.RestoreRefused, "occupied home"):
                smoke.restore(root / "backup", root / "fresh", root / "key", trust)
