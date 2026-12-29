"""Agent-native draft, check and receipt workflows."""
import json

from examples.factory import native, submit
from native_fixture import REFERENCE, NativeCase, compact, smoke

CASE = {"id": "fix-total", "status": "ready", "seconds": 5, "pairs": [{"input": "2 3", "expect": "42"}]}


class DraftTests(NativeCase):
    callers = ("alice", "bob", "carol", "dave")

    def template(self, ident="drafted"):
        return {"approved": True, "id": ident, "version": "v1", "repo_id": 17, "change": 8,
                "allowed_callers": ["operator", self.ids["carol"]], "isolation": "container", "max_attempts": 2,
                "repo": "local-app", "base": smoke.BASE, "head": smoke.GOOD,
                "base_archive_sha256": smoke.digest(self.base), "head_archive_sha256": smoke.digest(self.good),
                "runner": "python_unittest", "entry": "app.py", "watched": [smoke.WATCH],
                "dependency_sha256": smoke.digest(b""), "suite": "sales-fix", "kind": "fix"}

    def draft(self, ref="one", roles=None, **extra):
        roles = roles or {"author": ["alice"], "reviewer": ["bob"], "builder": ["carol", "operator"]}
        self.record("check-draft", ref, roles,
                    {"template": self.template(ref), "ticket": "Fix the total.", "review_seconds": 600, **extra})

    def test_uos_n03_draft_review_separation_and_withdrawal(self):
        self.draft()
        w = "check-draft"
        alice = self.paired()
        self.assertEqual(alice.call("factory.discover")["workflows"], [w])
        self.assertNotIn("workflows", self.paired("dave").call("factory.discover"))
        self.assertTrue(native.ready(alice, w, "one")["ready"])
        self.assertFalse((self.factory / "native-state").exists())
        with self.assertRaises(RuntimeError):
            self.remote("alice", w, "one", "bad", "propose", {"seconds": 1, "cases": [{"id": "x"}]}, True)
        with self.assertRaises(RuntimeError):
            self.remote("carol", w, "one", "nope", "propose", {"seconds": 1, "cases": [CASE]}, True)
        with self.assertRaises(RuntimeError):
            self.remote("dave", w, "one", "look", "status")
        proposed = self.remote("alice", w, "one", "p1", "propose", {"seconds": 30, "cases": [CASE]}, True)
        self.assertEqual((proposed["state"], proposed["seconds"]), ("drafted", 30))
        self.assertFalse((self.factory / "verification/one.json").exists())
        asked = self.local(w, "one", "r1", "request-review", write=True)
        self.assertEqual(asked["state"], "review")
        self.assertNotIn("2 3", json.dumps(asked))
        self.assertNotIn("binding", asked)
        with self.assertRaisesRegex(RuntimeError, "role_required"):
            self.local(w, "one", "d0", "decide", {"binding": "x", "decision": "approve"}, True)
        review = self.remote("bob", w, "one", "look", "status")
        self.assertEqual(review["cases"], [CASE])
        with self.assertRaises(RuntimeError):
            self.remote("bob", w, "one", "d1", "decide", {"binding": "0" * 64, "decision": "approve"}, True)
        decision = {"binding": review["binding"], "decision": "approve"}
        approved = self.remote("bob", w, "one", "d2", "decide", decision, True)
        self.assertEqual(approved["state"], "approved")
        self.restart()
        self.assertEqual(self.remote("bob", w, "one", "d2", "decide", decision, True), approved)
        self.assertEqual(self.remote("bob", w, "one", "d2", "resume"), approved)
        with self.assertRaises(RuntimeError):
            self.remote("bob", w, "one", "d2", "decide", {**decision, "decision": "reject"}, True)
        with self.assertRaises(RuntimeError):
            self.remote("bob", w, "one", "d3", "decide", decision, True)
        seen = self.remote("carol", w, "one", "look", "status")
        self.assertEqual(seen["state"], "approved")
        self.assertNotIn("fix-total", json.dumps(seen))
        self.assertEqual(self.local(w, "one", "look", "status"), seen)
        report = submit.run(self.paired("carol"), "drafted-1", approved["check"], 60)
        self.assertTrue(report["verified"])
        self.remote("alice", w, "one", "w1", "withdraw", write=True)
        self.assertFalse((self.factory / "verification/one.json").exists())
        with self.assertRaises(RuntimeError):
            self.paired("carol").call("factory.onboard", target="private-check", text=compact(approved["check"]))

    def test_uos_n03_fixture_rejection_self_approval_and_stale_policy(self):
        w = "check-draft"
        self.draft("two", {"author": ["operator"], "reviewer": ["operator", "bob"]}, fixture=[CASE])
        self.local(w, "two", "p1", "propose", {"seconds": 4, "fixture": True}, True)
        review = self.local(w, "two", "r1", "request-review", write=True)
        with self.assertRaisesRegex(RuntimeError, "self_approval"):
            self.local(w, "two", "d1", "decide", {"binding": review["binding"], "decision": "approve"}, True)
        rejected = self.remote("bob", w, "two", "d2", "decide", {"binding": review["binding"], "decision": "reject"}, True)
        self.assertEqual((rejected["state"], rejected["rejections"]), ("rejected", 1))
        again = self.local(w, "two", "p2", "propose", {"seconds": 6, "cases": [CASE]}, True)
        self.assertEqual((again["seconds"], again["rejections"]), (10, 1))
        review = self.local(w, "two", "r2", "request-review", write=True)
        self.draft("two", {"author": ["operator"], "reviewer": ["operator", "bob"]})
        with self.assertRaises(RuntimeError):
            self.remote("bob", w, "two", "d3", "decide", {"binding": review["binding"], "decision": "approve"}, True)
        self.assertFalse((self.factory / "verification/two.json").exists())


class LifecycleTests(NativeCase):
    def test_uos_n04_paired_and_resident_feedback_budget_and_routes(self):
        spec = json.loads((self.factory / "verification/change-17.json").read_text())
        spec["cases"][0]["expect"] = "41"
        spec["max_attempts"] = 2
        self.write("verification/change-17.json", spec)
        alice = self.paired()
        self.assertEqual(alice.call("factory.discover")["verification"]["isolations"], ["container"])
        with self.assertRaisesRegex(RuntimeError, "isolation unavailable"):
            submit.verification_preflight(alice, {**REFERENCE, "isolation": "gvisor"})
        with self.assertRaises(ValueError):
            submit.verification_request("change-17", "v3", "gateway")
        report = submit.run(alice, "miss-1", REFERENCE, 60)
        self.assertEqual((report["status"], report["verified"]), ("failed", False))
        self.assertEqual(submit.verification_feedback(alice, "miss-1")["category"], "feedback_unavailable")
        self.write(f"verification/feedback/{self.ids['alice']}.json", {"consented": True})
        self.write("verification/feedback/operator.json", {"consented": True})
        self.assertEqual(submit.verification_feedback(alice, "miss-1"),
                         {"category": "unmet_acceptance", "next": "propose"})
        again = alice.call("factory.submit", target="miss-1", text=compact(REFERENCE))
        self.assertEqual(again["name"], "miss-1")
        with self.assertRaises(RuntimeError):
            alice.call("factory.submit", target="miss-1", text=compact({**REFERENCE, "version": "v4"}))
        with self.assertRaises(RuntimeError):
            self.paired("bob").call("factory.status", target="miss-1", text="feedback")
        local = self.resident("factory.submit", "miss-2", REFERENCE)
        self.assertEqual(local["status"], "failed")
        self.assertEqual(self.resident("factory.status", "miss-2", "feedback"),
                         {"category": "exhausted_attempts", "next": None})
        self.assertEqual(submit.verification_feedback(alice, "miss-1"),
                         {"category": "exhausted_attempts", "next": None})
        ledger = json.loads((self.home / smoke.LEDGER).read_text())
        self.assertEqual(len(ledger["attempts"]), 2)
        self.write(f"verification/feedback/{self.ids['alice']}.json", {"consented": False})
        self.assertEqual(submit.verification_feedback(alice, "miss-1")["category"], "feedback_unavailable")


class ReceiptTests(NativeCase):
    def test_uos_n05_paired_and_resident_receipt_readback(self):
        from examples.factory import pr_check
        alice = self.paired()
        expected = {"version": "v3", "base": smoke.BASE, "head": smoke.GOOD}
        report = submit.run(alice, "proof-1", REFERENCE, 60)
        self.assertTrue(report["verified"])
        self.assertEqual(submit.verification_receipt(alice, "proof-1", **expected)["outcome"], "unavailable")
        key = smoke.ed25519_public((self.home / smoke.SIGNER).read_bytes())
        for caller in (self.ids["alice"], "operator", self.ids["bob"]):
            self.write(f"verification/pins/{caller}.json", {"public_key": key})
        view = submit.verification_receipt(alice, "proof-1", **expected)
        self.assertEqual(view, {"job": "proof-1", **expected, "outcome": "pass", "cleanup": "clear"})
        self.assertEqual(submit.verification_receipt(alice, "proof-1", "v3", smoke.BASE, smoke.BAD)["outcome"], "invalid")
        binding = {"repo_id": 17, "number": 4, "base": smoke.BASE, "head": smoke.GOOD}
        name = pr_check.job_name(binding)
        submit.run(alice, name, REFERENCE, 60)
        self.assertTrue(pr_check.accept(alice, binding, "v3")["verified"])
        with self.assertRaises(pr_check.Rejected):
            pr_check.accept(alice, binding, "v4")
        with self.assertRaises(RuntimeError):
            submit.verification_receipt(self.paired("bob"), "proof-1", **expected)
        with self.assertRaises(RuntimeError):
            submit.collect_evidence(alice, "proof-1")
        for action, text in (("factory.artifacts", "manifest"), ("factory.publish", "0" * 64)):
            with self.assertRaises(RuntimeError):
                alice.call(action, target="proof-1", text=text)
        with self.assertRaises(RuntimeError):
            alice.call("factory.install", target="proof-1", text=compact(REFERENCE))
        self.assertEqual(alice.call("factory.status", target="proof-1")["verified"], True)

        self.assertEqual(self.resident("factory.submit", "proof-2", REFERENCE)["status"], "completed")
        local = self.resident("factory.status", "proof-2", {"receipt": expected})
        self.assertEqual(local, {"job": "proof-2", **expected, "outcome": "pass", "cleanup": "clear"})
        stored = next((self.factory / "installed").glob("*/jobs/proof-1.receipt"))
        packet = json.loads(stored.read_text())
        packet["payload"] = packet["payload"].replace('"pass"', '"fail"')
        stored.write_text(json.dumps(packet))
        self.assertEqual(submit.verification_receipt(alice, "proof-1", **expected)["outcome"], "invalid")
        self.assertEqual(alice.call("factory.status", target="proof-1")["status"], "completed")

        spec = json.loads((self.factory / "verification/change-17.json").read_text())
        spec["cases"][0]["expect"] = "41"
        spec["change"] = 9
        self.write("verification/change-17.json", spec)
        self.assertEqual(self.resident("factory.status", "proof-2", {"receipt": expected})["outcome"], "unavailable")
        submit.run(alice, "proof-3", REFERENCE, 60)
        self.assertEqual(submit.verification_receipt(alice, "proof-3", **expected)["outcome"], "fail")
