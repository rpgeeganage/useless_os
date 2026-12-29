"""Private-check discovery through a real enrolled device."""
import hashlib
import json

from examples.factory import submit
from native_fixture import REFERENCE, NativeCase, compact, smoke


class PrivateCheckTests(NativeCase):
    def effects(self):
        installed = self.factory / "installed"
        jobs = sorted(installed.glob("*/jobs/*.json")) if installed.exists() else []
        ledger = self.home / smoke.LEDGER
        return jobs, ledger.read_bytes() if ledger.exists() else None

    def test_uos_n02_paired_and_resident_share_private_check_readiness(self):
        alice = self.paired()
        tools = {tool["name"]: tool for tool in alice.request("/a2c/tools")["tools"]}
        self.assertIn("private-check", json.dumps(tools["factory.onboard"]))
        catalog = alice.call("factory.discover")
        self.assertEqual(catalog["verification"]["task"], "private-check")
        self.assertNotIn("change-17", json.dumps(catalog))
        before = self.effects()
        ready = submit.verification_preflight(alice, REFERENCE)
        self.assertEqual(ready, {"task": "private-check", "ready": True, "isolation": "container",
                                 "blocked": [], "submitted": False})
        resident = self.resident("factory.onboard", "private-check", REFERENCE)
        paired = alice.call("factory.onboard", target="private-check", text=compact(REFERENCE))
        self.assertEqual(resident, paired)
        self.assertEqual(resident["request"], REFERENCE)
        legacy = alice.call("factory.onboard", target="build", text=compact(REFERENCE))
        self.assertEqual((legacy["task"], legacy["ready"]), ("verification", True))

        for body in ({}, {"verification": "change-17"}, {**REFERENCE, "test_only": True},
                     {**REFERENCE, "caller": "operator"}, {**REFERENCE, "headroom": False},
                     {**REFERENCE, "headroom": None}, {**REFERENCE, "isolation": "managed"},
                     {**REFERENCE, "version": "v" * 49}):
            with self.assertRaisesRegex(RuntimeError, "invalid_private_check"):
                self.resident("factory.onboard", "private-check", body)
            with self.assertRaises(RuntimeError):
                alice.call("factory.onboard", target="private-check", text=compact(body))
        with self.assertRaisesRegex(RuntimeError, "verification_unavailable"):
            self.resident("factory.onboard", "private-check", {**REFERENCE, "version": "v4"})
        with self.assertRaisesRegex(RuntimeError, "verification_unavailable"):
            self.resident("factory.onboard", "private-check", {**REFERENCE, "isolation": "microvm"})

        bob = self.paired("bob")
        self.assertNotIn("verification", bob.call("factory.discover"))
        with self.assertRaisesRegex(RuntimeError, "verification unavailable"):
            submit.verification_preflight(bob, REFERENCE)
        with self.assertRaises(RuntimeError):
            bob.call("factory.onboard", target="private-check", text=compact(REFERENCE))

        spec = (self.factory / "verification/change-17.json").read_bytes()
        self.write("verification-profiles/change-17.json", {
            "id": "change-17", "version": "v3", "spec_sha256": hashlib.sha256(spec).hexdigest(),
            "engine": "container", "architectures": ["aarch64", "x86_64"],
            "memory_mib": 2048, "cpus": 2, "disk_mib": 1024})
        (self.home / "capacity.stub").write_text(
            "arch aarch64\nram_kb 2097152\navailable_kb 524288\ncpu_count 2\ndisk_free_bytes 536870912\n")
        small = submit.verification_preflight(alice, REFERENCE, headroom=True)
        self.assertFalse(small["ready"])
        self.assertIn("memory_insufficient", small["blocked"])
        self.assertEqual(sorted(self.resident("factory.onboard", "private-check", {**REFERENCE, "headroom": True})["blocked"]),
                         small["blocked"])
        (self.home / "capacity.stub").unlink()
        self.assertEqual(self.effects(), before)

        original = alice.call

        def lose(action, **args):
            result = original(action, **args)
            if action == "factory.submit":
                raise TimeoutError("lost")
            return result

        alice.call = lose
        report = submit.run(alice, "check-17", REFERENCE, 60)
        self.assertEqual(submit.completion(report, 60), ("completed", 0))
        self.restart()
        again = submit.verification_resume(self.paired(), "check-17", REFERENCE, 0)
        self.assertTrue(again["request_matches"])
        with self.assertRaises(RuntimeError):
            submit.verification_resume(self.paired(), "check-17", {**REFERENCE, "version": "v4"}, 0)
        self.resident("factory.submit", "local-17", REFERENCE)
        local = self.wait(lambda: self.resident("factory.status", "local-17", REFERENCE))
        self.assertEqual(submit.completion(local, 60), ("completed", 0))
        self.assertTrue(local["request_matches"])

        self.cli("enroll", "--revoke", "alice")
        with self.assertRaisesRegex(RuntimeError, "HTTP 401"):
            submit.verification_preflight(self.paired(), REFERENCE)
