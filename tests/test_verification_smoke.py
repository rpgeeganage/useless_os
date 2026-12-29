"""Automated checks for the local verification harness."""
import importlib.util
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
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
            self.assertEqual(result[variant]["status"], "failed")
            self.assertEqual(result[variant]["cleanup"], "clear")
        self.assertEqual(result["good"]["cleanup"], "clear")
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


SHIM_SPEC = importlib.util.spec_from_file_location("fixture_docker", ROOT / "scripts/fixture_docker.py")
shim = importlib.util.module_from_spec(SHIM_SPEC)
SHIM_SPEC.loader.exec_module(shim)


class FixtureTransportTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(tempfile.mkdtemp(prefix="uos-n01-", dir="/tmp"))
        self.addCleanup(shutil.rmtree, self.root, True)
        self.engine = smoke.Engine(self.root / "engine.sock")
        self.addCleanup(self.engine.close)
        self.sock = str(self.engine.sock)
        _, payload = shim.request(self.sock, "POST", "/containers/create?name=box", b"{}")
        self.box = json.loads(payload)["Id"]

    def upload(self, chunks, delay=0.0):
        body = json.dumps({"Cmd": ["dd", "of=/workspace/source.tar.gz", "status=none"]}).encode()
        _, payload = shim.request(self.sock, "POST", f"/containers/{self.box}/exec", body)
        exec_id = json.loads(payload)["Id"]
        start = b'{"Detach": false, "Tty": false}'
        conn = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        conn.connect(self.sock)
        conn.sendall(f"POST /exec/{exec_id}/start HTTP/1.1\r\nHost: localhost\r\n"
                     f"Content-Length: {len(start)}\r\n\r\n".encode() + start)
        raw = b""
        while b"\r\n\r\n" not in raw:
            raw += conn.recv(65536)
        for chunk in chunks:
            conn.sendall(chunk)
            time.sleep(delay)
            conn.setblocking(False)
            with self.assertRaises(BlockingIOError):
                conn.recv(1)
            conn.setblocking(True)
        conn.shutdown(socket.SHUT_WR)
        while conn.recv(65536):
            pass
        conn.close()
        return json.loads(shim.request(self.sock, "GET", f"/exec/{exec_id}/json")[1])["ExitCode"]

    def run_cli(self, *command, stdin=b""):
        return subprocess.run(
            [sys.executable, "-B", str(ROOT / "scripts/fixture_docker.py"), "--host", "unix://" + self.sock,
             "exec", "--interactive", self.box, *command],
            input=stdin, capture_output=True, timeout=20)

    def test_uos_n01_delayed_upload_is_evaluated_only_after_eof(self):
        blob = smoke.archive("BAD")
        self.assertEqual(self.upload([blob[:10], blob[10:40], blob[40:]], delay=0.2), 0)
        self.assertEqual(self.run_cli("python3", "app.py").stdout, b"58\n")
        self.assertEqual(self.run_cli("dd", "of=/workspace/source.tar.gz", "status=none",
                                      stdin=smoke.archive("GOOD")).returncode, 0)
        self.assertEqual(self.run_cli("python3", "app.py").stdout, b"42\n")
        self.assertEqual(self.run_cli("dd", "of=/workspace/source.tar.gz", "status=none",
                                      stdin=smoke.archive("BASE")).returncode, 0)
        self.assertEqual(self.run_cli("python3", "app.py").stdout, b"50\n")
        self.assertEqual(self.run_cli("dd", "of=/workspace/source.tar.gz", "status=none",
                                      stdin=smoke.archive("REGRESS")).returncode, 0)
        self.assertEqual(self.run_cli("python3", "app.py").stdout, b"42\n")
        self.assertEqual(self.run_cli("python3", "-m", "unittest").returncode, 1)

    def test_uos_n01_truncated_upload_fails_and_keeps_the_previous_revision(self):
        blob = smoke.archive("GOOD")
        self.assertEqual(self.upload([blob[: len(blob) // 2]]), 1)
        self.assertEqual(self.run_cli("dd", "of=/workspace/source.tar.gz", "status=none",
                                      stdin=blob[:-8]).returncode, 1)
        self.assertEqual(self.run_cli("python3", "app.py").stdout, b"50\n")

    def test_uos_n01_supervised_submission_refuses_a_truncated_upload(self):
        search = os.environ.get("PATH", "")
        home = self.root / "device"
        self.addCleanup(os.environ.__setitem__, "PATH", search)
        self.addCleanup(smoke.stop_owner, home)
        shutil.copytree(ROOT / "trusted", self.root / "trusted")
        tools = self.root / "tools"
        tools.mkdir()
        shim_path = str(ROOT / "scripts/fixture_docker.py")
        wrapper = tools / "docker"
        wrapper.write_text(
            f"#!{sys.executable}\nimport subprocess, sys\n"
            "data = sys.stdin.buffer.read() if 'exec' in sys.argv else b''\n"
            "if 'of=/workspace/source.tar.gz' in sys.argv:\n    data = data[:len(data) // 2]\n"
            f"sys.exit(subprocess.run([sys.executable, '-B', {shim_path!r}, *sys.argv[1:]], input=data).returncode)\n")
        wrapper.chmod(0o700)
        os.environ["PATH"] = str(tools) + os.pathsep + search
        binary = smoke.binary()
        smoke.device(binary, home, "init")
        smoke.device(binary, home, "boot")
        base, good = smoke.archive("BASE"), smoke.archive("GOOD")
        smoke.prepare(home, self.sock, {smoke.BASE: base, smoke.GOOD: good})
        smoke.write_spec(home / "factory/verification/change-17.json", base, good, smoke.GOOD)
        result = smoke.submit(binary, home, "refund-cut")
        self.assertEqual(result["status"], "failed")
        self.assertIs(result["verified"], False)
        self.assertEqual(result["cleanup"], "clear")
