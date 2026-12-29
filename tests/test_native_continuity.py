"""Agent-native rehearsal, recovery and continuity workflows."""
import json
import time

from examples.factory import native, program, submit
from native_fixture import REFERENCE, NativeCase, compact, smoke


class RehearsalTests(NativeCase):
    def test_uos_n12_both_callers_plan_track_and_rehearse(self):
        w = "rollout-rehearsal"
        self.program(builder=False, probeSeconds=600, mergedSource={"repoId": 17, "maxAgeSeconds": 600})
        alice = self.paired()
        objective = {"program": "app", "goal": "change", "files": {"app": {"app.py": "print(1)\n"}}}
        for call in (lambda a, t, b=None: alice.call(a, target=t, **({"text": compact(b)} if b else {})),
                     lambda a, t, b=None: self.resident(a, t, b)):
            plan = call("factory.negotiate", "app", objective)
            self.assertTrue(plan["simulation"])
            deploy = call("factory.negotiate", "app", {"program": "app", "goal": "change", "deploy": True})
            self.assertIn("merge_evidence_missing", deploy["blocked"])
            call("factory.objective", "plan-1", objective)
            self.assertEqual(call("factory.progress", "plan-1")["name"], "plan-1")
            try:
                rolled = call("factory.rollout", "roll-1", {"program": "app", "op": "check"})
                self.assertNotEqual(rolled["status"], "completed")
            except RuntimeError:
                pass
        self.record(w, "app", {"rehearser": ["alice", "operator"]}, {"program": "app", "max_age": 600})
        self.assertTrue(native.ready(alice, w, "app")["ready"])
        self.discovered(w, "app")
        paired = self.remote("alice", w, "app", "look", "status")
        local = self.local(w, "app", "look", "status")
        self.assertEqual(paired["states"], local["states"])
        self.assertEqual(paired["states"]["observed_merge"], "missing")
        self.assertEqual(paired["external_effects"], 0)
        change = {"generation": "base", "revision": smoke.BASE, "archive_sha256": smoke.digest(self.base)}
        with self.assertRaisesRegex(RuntimeError, "release_changed"):
            self.remote("alice", w, "app", "r1", "rehearse", change, True)
        with self.assertRaisesRegex(RuntimeError, "release_changed"):
            self.local(w, "app", "r1", "rehearse", change, True)
        self.assertFalse(list((self.factory / "installed").glob("*/releases/*.json")))


class RecoveryTests(NativeCase):
    def test_uos_n13_recovery_status_and_rehearsal_for_both_callers(self):
        w = "recovery-rehearsal"
        self.program(builder=False)
        alice = self.paired()
        objective = {"program": "app", "goal": "change", "files": {"app": {"app.py": "print(1)\n"}}}
        alice.call("factory.objective", target="op-1", text=compact(objective))
        self.wait(lambda: alice.call("factory.progress", target="op-1"))
        self.assertEqual(program.recovery(alice, "op-1")["effects"], "settled")
        path = self.factory / f"installed/caller-{self.ids['alice']}/operations/op-1.json"
        saved = json.loads(path.read_text())
        path.write_text(json.dumps({**saved, "reason": "transition_uncertain"}))
        self.restart()
        alice = self.paired()
        for _ in range(2):
            view = program.recovery(alice, "op-1")
            self.assertEqual((view["effects"], view["readback_required"], view["replay_allowed"]), ("unknown", True, False))
        with self.assertRaises(RuntimeError):
            program.recovery(self.paired("bob"), "op-1")
        with self.assertRaises(RuntimeError):
            program.incident(self.paired("bob"), "app")
        self.resident("factory.objective", "op-1", objective)
        self.assertEqual(self.resident("factory.progress", "op-1", "recovery")["operation"], "op-1")
        self.write("installed/operator/releases/app.json", {"current": {}, "incidents": [
            {"operation": "op-1", "cause": "canary_degraded", "status": "blocked", "diagnosis": {"x": "SECRET"},
             "escalation": {"id": "e" * 64}}]})
        seen = self.resident("factory.progress", "app", "incident")
        self.assertEqual((seen["delivery"], seen["received"]), ("unqueued", False))
        self.assertNotIn("SECRET", json.dumps(seen))
        with self.assertRaises(RuntimeError):
            program.incident(alice, "app")

        self.record(w, "loop", {"rehearser": ["alice", "operator"]}, {"scenario": "recovery"})
        self.discovered(w, "loop")
        self.assertEqual(self.remote("alice", w, "loop", "look", "status")["state"], "unrun")
        report = self.remote("alice", w, "loop", "go", "run", write=True)
        self.assertEqual(report["counts"], {"objectives": 1, "deliveries": 1, "merge_calls": 0,
                                            "rollbacks": 1, "incidents": 1})
        self.assertTrue(all(stage["simulated"] for stage in report["stages"]))
        self.restart()
        self.assertEqual(self.remote("alice", w, "loop", "go", "resume"), report)
        self.assertEqual(self.remote("alice", w, "loop", "again", "run", write=True), report)
        self.assertEqual(self.local(w, "loop", "go", "run", write=True), report)
        with self.assertRaisesRegex(RuntimeError, "workflow_unavailable"):
            self.remote("bob", w, "loop", "look", "status")


class ContinuityTests(NativeCase):
    def real_state(self):
        kept = {}
        for pattern in ("factory/provenance.key", "factory/verification/**/*.json", "secrets/callers.json",
                        "factory/installed/*/jobs/*", "factory/runtime.json"):
            for path in self.home.glob(pattern):
                kept[str(path)] = path.read_bytes()
        return kept

    def test_uos_n14_restore_and_continuity_for_both_callers(self):
        import sys
        import tempfile
        sys.path.insert(0, str(smoke.ROOT / "scripts"))
        import runtime_conformance
        both = {"alice": lambda *a, **k: self.remote("alice", *a, **k), "operator": self.local}
        roles = ["alice", "operator"]
        w = "restore-rehearsal"
        before = self.real_state()
        self.record(w, "good", {"rehearser": roles}, {"scenario": "restore"})
        self.record(w, "bad", {"rehearser": roles}, {"scenario": "wrong-signer"})
        for who, call in both.items():
            with self.assertRaisesRegex(RuntimeError, "invalid_workflow_request"):
                call(w, "good", "path", "run", {"home": str(self.home)}, write=True)
            view = call(w, "good", "go", "run", write=True)
            self.assertEqual((view["state"], view["reissued"], view["pending"]), ("restored", 0, ["pending"]))
            for key in ("signer_preserved", "signature_readback", "ledger_preserved", "permissions_preserved",
                        "revoked_access_preserved", "signer_with_custodian"):
                self.assertTrue(view[key], key)
            self.assertEqual(call(w, "bad", "no", "run", write=True)["refusal"], "wrong_identity")
        self.restart()
        self.assertEqual(self.remote("alice", w, "good", "go", "resume")["state"], "restored")
        with self.assertRaisesRegex(RuntimeError, "workflow_unavailable"):
            self.remote("bob", w, "good", "look", "status")
        self.assertEqual(self.real_state(), before)

        c = "device-continuity"
        spec = (self.factory / "verification/change-17.json").read_bytes()
        self.write("verification-profiles/change-17.json", {
            "id": "change-17", "version": "v3", "spec_sha256": smoke.digest(spec), "engine": "container",
            "architectures": ["aarch64", "x86_64"], "memory_mib": 1024, "cpus": 1, "disk_mib": 2048})
        profile = smoke.digest((self.factory / "verification-profiles/change-17.json").read_bytes())
        data = {"request": REFERENCE, "profile_sha256": profile, "device": "simulated-arm", "runtime_sha256": "a" * 64}
        self.record(c, "edge", {"reader": [*roles, "bob"]}, data)
        with self.assertRaisesRegex(RuntimeError, "workflow_unavailable"):
            self.remote("bob", c, "edge", "look", "capacity")
        with tempfile.TemporaryDirectory() as folder:
            saved = runtime_conformance.simulated_edge(folder)
        self.write(f"native-remote/{c}/edge.json", {"edge": saved})
        stub = self.home / "capacity.stub"
        for who, call in both.items():
            stub.write_text("arch aarch64\nram_kb 16777216\ncpu_count 8\ndisk_free_bytes 1073741824\n")
            low = call(c, "edge", "look", "capacity")
            self.assertEqual((low["request"], low["profile"]["sha256"]), (REFERENCE, profile))
            self.assertIn("disk_insufficient", low["blocked"])
            self.assertEqual((low["fits"], low["worker_starts"], low["physical_drill"]), (False, 0, "owner_action"))
            stub.write_text("")
            self.assertEqual(call(c, "edge", "look", "capacity")["measured"]["free_disk_mib"], "unknown")
            stub.write_text("arch aarch64\nram_kb 16777216\ncpu_count 8\ndisk_free_bytes 17179869184\n")
            self.assertTrue(call(c, "edge", "look", "capacity")["fits"])
            edge = call(c, "edge", "look", "edge")
            self.assertEqual((edge["state"], edge["evidence_source"], edge["architecture"], edge["cleanup"],
                              edge["signature_readback"]), ("simulated", "simulated", "aarch64", "clear", "simulated"))
            self.assertEqual(edge["restart"], {"before": "boot-1", "after": "boot-2"})
            self.assertEqual(edge["capacity"]["power_w"], "unknown")
        self.assertTrue(native.ready(self.paired(), c, "edge")["ready"])
        self.discovered(c, "edge")
        self.record(c, "other", {"reader": roles}, {**data, "device": "other-arm"})
        self.write(f"native-remote/{c}/other.json", {"edge": saved})
        self.assertIn("device_mismatch", self.local(c, "other", "look", "edge")["blocked"])
        self.assertEqual(self.real_state(), before)
        self.assertFalse((self.factory / f"native-state/{c}").exists())
        self.cli("enroll", "--revoke", "alice")
        with self.assertRaises(RuntimeError):
            self.remote("alice", c, "edge", "look", "capacity")
