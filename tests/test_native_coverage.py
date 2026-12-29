"""Agent-native infrastructure review and coverage checks."""
import hashlib
import json
import subprocess
import sys
import unittest

from examples.factory import infra_review, native
from native_fixture import ROOT, NativeCase
from test_infra_review import plan, resource


class InfraTests(NativeCase):
    def install(self, ref, base, candidate, manifest, owners=None):
        parts = {"baseline": base, "candidate": candidate, "manifest": manifest}
        for part, body in parts.items():
            self.write(f"native/infra-review/{ref}/{part}.json", body)
        data = {f"{part}_sha256": hashlib.sha256(body).hexdigest() for part, body in parts.items()}
        data["owners"] = {"web": "team", "cache": "team"} if owners is None else owners
        self.record("infra-review", ref, {"reviewer": ["alice", "operator"]}, data)

    def test_uos_n15_both_callers_match_the_review_library(self):
        w = "infra-review"
        base = plan(resource("web"), resource("cache"))
        limit = resource(capacity={"cpu_millis": 1000, "memory_mib": 1024, "replicas": 4})
        del limit["name"]
        manifest = json.dumps({"schema": 1, "baseline_sha256": hashlib.sha256(base).hexdigest(),
                               "resources": {"web": limit, "cache": limit}, "removals": []}).encode()
        cases = {
            "same": (base, "unchanged"),
            "grown": (plan(resource(capacity={"cpu_millis": 900, "memory_mib": 512, "replicas": 2}),
                           resource("cache")), "within_manifest"),
            "removed": (plan(resource()), "blocked"),
            "unknown": (plan(resource(exposure="${EXPOSURE}"), resource("cache")), "needs_review"),
            "twice": (plan(resource(), resource()), "refused"),
            "format": (plan(resource(), fmt="other"), "refused"),
        }
        before = sorted(p for p in self.factory.rglob("*") if p.is_file())
        for ref, (candidate, decision) in cases.items():
            self.install(ref, base, candidate, manifest)
            library = infra_review.review(base, candidate, manifest)
            paired = self.remote("alice", w, ref, "look", "review")
            self.assertEqual(paired, self.local(w, ref, "look", "review"))
            self.assertEqual(paired["decision"], decision)
            for key in ("decision", "refusal", "artifacts", "write_authority", "effects", "changes"):
                self.assertEqual(paired[key], library[key], key)
            self.assertEqual(paired["unresolved"], library["unknown"])
            self.assertEqual([r["reason"] for r in paired["reasons"]], [r["reason"] for r in library["reasons"]])
            text = json.dumps(paired)
            for private in ("cache", "storage:read", "EXPOSURE", "internal"):
                self.assertNotIn(private, text)
        self.discovered(w, "same")
        self.install("owners", base, base, manifest, {"web": "team"})
        self.assertEqual(self.local(w, "owners", "look", "review")["refusal"], "ambiguous_ownership")
        self.assertEqual(native.ready(self.paired(), w, "owners")["blocked"], ["ambiguous_ownership"])
        with self.assertRaisesRegex(RuntimeError, "invalid_workflow_request"):
            self.remote("alice", w, "same", "look", "review", {"apply": True})
        with self.assertRaisesRegex(RuntimeError, "workflow_unavailable"):
            self.remote("bob", w, "same", "look", "review")
        after = sorted(p for p in self.factory.rglob("*") if p.is_file() and "native/infra-review" not in str(p))
        self.assertEqual(after, before)


class DemoTests(unittest.TestCase):
    def test_uos_n16_offline_demonstration(self):
        run = subprocess.run([sys.executable, "-B", str(ROOT / "scripts/native_demo.py")], cwd=ROOT,
                             capture_output=True, text=True, timeout=240)
        self.assertEqual(run.returncode, 0, run.stderr)
        report = json.loads(run.stdout)
        self.assertEqual((report["read_only_submissions"], report["paired_submissions"]), (0, 1))
        self.assertTrue(report["reconnected"] and report["second_caller_denied"] and report["resident_matches"])
        self.assertEqual(report["result"]["cleanup"], "clear")


class TransportTests(NativeCase):
    def test_uos_n16_private_transports_stay_with_the_resident(self):
        alice = self.paired()
        tools = {tool["name"] for tool in alice.request("/a2c/tools")["tools"]}
        for action in ("mind.ask", "llm.probe", "peer.tell", "peer.login"):
            self.assertNotIn(action, tools)
            with self.assertRaises(RuntimeError) as refused:
                alice.call(action, target="lab", text="PRIVATE-PROMPT")
            self.assertNotIn("PRIVATE-PROMPT", str(getattr(refused.exception, "reason", "")))
        with self.assertRaises(RuntimeError) as failed:
            self.resident("peer.tell", "lab", "PRIVATE-PROMPT")
        self.assertNotIn("PRIVATE-PROMPT", str(failed.exception))
