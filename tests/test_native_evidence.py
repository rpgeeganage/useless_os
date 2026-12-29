"""Agent-native study, comparison and host evidence workflows."""
import json

from examples.factory import native
from native_fixture import NativeCase
from scripts import pr_trial, trial_replay

PAIRS = [{"input": "50 -8", "expect": "42"}, {"input": "-7 -3", "expect": "-10"}]


def roster(count=3):
    return [{"id": f"t{i}", "repo": "secret-repo", "base": "a" * 40, "head": f"{i + 1:040x}", "ticket": f"Ticket {i}"}
            for i in range(count)]


def cases():
    return [{"id": "t0", "status": "ready", "seconds": 10, "pairs": PAIRS},
            {"id": "t1", "status": "ready", "seconds": 20, "pairs": PAIRS},
            {"id": "t2", "status": "cannot_author", "seconds": 5, "pairs": []}]


def labels():
    return [{"id": "t0", "label": "defect", "corroborated": True},
            {"id": "t1", "label": "clean", "corroborated": True},
            {"id": "t2", "label": "unknown", "corroborated": False}]


class StudyTests(NativeCase):
    callers = ("alice", "bob", "carol")

    def test_uos_n09_blind_freeze_replay_and_score(self):
        w = "study"
        spec = {k: v for k, v in trial_replay.refund_spec().items() if k != "cases"}
        data = {"evidence": "synthetic", "roster": roster(),
                "replays": {"t0": {"spec": spec, "adapter": "absolute"}, "t1": {"spec": spec, "adapter": None}}}
        roles = {"author": ["alice"], "replayer": ["bob"], "scorer": ["operator", "carol"]}
        self.record(w, "trial", roles, data)
        self.record(w, "dup", roles, {**data, "roster": roster() + roster(1)})
        s = {"study": "s1"}
        with self.assertRaisesRegex(RuntimeError, "duplicate_id"):
            self.remote("alice", w, "dup", "x", "blind", s, True)
        self.assertTrue(native.ready(self.paired(), w, "trial")["ready"])
        self.discovered(w, "trial")
        with self.assertRaisesRegex(RuntimeError, "role_required"):
            self.remote("bob", w, "trial", "x", "blind", s, True)
        blind = self.remote("alice", w, "trial", "b1", "blind", s, True)
        self.assertEqual(blind["tickets"][0], {"id": "t0", "ticket": "Ticket 0"})
        frozen = self.remote("alice", w, "trial", "f1", "freeze", {**s, "cases": cases()}, True)
        digest = {**s, "digest": frozen["digest"]}
        self.assertEqual(frozen["digest"], pr_trial.freeze(cases()))
        changed = cases()
        changed[0]["seconds"] = 11
        with self.assertRaisesRegex(RuntimeError, "digest_conflict"):
            self.remote("alice", w, "trial", "f2", "freeze", {**s, "cases": changed}, True)
        self.restart()
        self.assertEqual(self.remote("alice", w, "trial", "f1", "resume"), frozen)
        with self.assertRaisesRegex(RuntimeError, "digest_conflict"):
            self.remote("bob", w, "trial", "r0", "replay", {**s, "digest": "0" * 64}, True)
        replayed = self.remote("bob", w, "trial", "r1", "replay", digest, True)
        self.assertEqual(replayed["replay"]["observed"], 1)
        self.assertEqual(replayed["replay"]["unrun"], {"unconfirmed_isolation": 1, "unrun": 1})
        self.assertEqual(self.remote("bob", w, "trial", "look", "replay-status", s), replayed)
        remote = "native-remote/study/trial.json"
        review = [{"id": "t0", "arm": "review", "result": "flag", "digest": frozen["digest"]}]
        self.write(remote, {"s1": {"labels": labels(), "runs": []}})
        with self.assertRaisesRegex(RuntimeError, "missing_arm"):
            self.local(w, "trial", "c0", "score", digest, True)
        self.write(remote, {"s1": {"labels": labels(), "runs": [{**review[0], "digest": "0" * 64}]}})
        with self.assertRaisesRegex(RuntimeError, "stale_digest"):
            self.local(w, "trial", "c1", "score", digest, True)
        self.write(remote, {"s1": {"labels": labels(), "runs": review}})
        scored = self.local(w, "trial", "c2", "score", digest, True)
        score = scored["score"]
        self.assertEqual((score["catches"], score["incomplete"], score["cannot_author"], score["unknown"]), (1, 2, 1, 1))
        self.assertEqual((scored["evidence"], scored["field_validation"], score["attempts"]), ("synthetic", False, 2))
        self.write(remote, {"s1": {"labels": labels(), "runs": [{**review[0], "result": "pass"}]}})
        self.assertEqual(self.remote("carol", w, "trial", "c3", "score", digest, True), scored)
        self.assertEqual(self.remote("bob", w, "trial", "r2", "replay", digest, True)["replay"], replayed["replay"])
        seen = json.dumps(self.remote("alice", w, "trial", "look", "status", s))
        for hidden in ("secret-repo", "defect", "score", "a" * 40):
            self.assertNotIn(hidden, seen)
        with self.assertRaisesRegex(RuntimeError, "role_required"):
            self.remote("alice", w, "trial", "look", "replay-status", s)
        self.assertTrue((self.factory / "native-sealed/study/trial/frozen-s1.json").exists())
        self.assertNotIn("50 -8", (self.factory / "native-state/study/trial.json").read_text())

        self.record(w, "past", roles, {**data, "evidence": "historical"})
        self.remote("alice", w, "past", "b2", "blind", s, True)
        self.remote("alice", w, "past", "f3", "freeze", {**s, "cases": cases()}, True)
        past = self.remote("bob", w, "past", "r3", "replay", digest, True)["replay"]
        self.assertEqual((past["observed"], past["historical"]), (0, "pending"))


class ComparisonTests(NativeCase):
    def test_uos_n10_aggregate_comparisons_hide_identifiers(self):
        w = "comparison"
        digest = pr_trial.freeze(cases())
        runs = [{"id": i, "arm": arm, "result": result, "digest": digest}
                for i, result in (("t0", "flag"), ("t1", "pass")) for arm in pr_trial.ARMS]
        reviewer = {"roster": roster(), "cases": cases(), "labels": labels(), "runs": runs, "digest": digest,
                    "costs": [{"id": "t0", "cost_micros": 5, "seconds": 3}], "evidence": "synthetic"}

        def attempt(agent, task, **changes):
            return {"agent": agent, "task": task, "attempt": 1, "verdict": "pass", "verified": True,
                    "suite_sha256": "a" * 64, "revision": "b" * 40, "environment": "env", "time_budget_s": 60,
                    "token_budget": 100, "elapsed_s": 1, "intervention_minutes": 0, "cost_micros": None, **changes}

        agents = {"schema": 1, "evidence": "fixture", "agents": ["secret-a", "secret-b"], "attempts": [
            attempt("secret-a", "secret-t1"), attempt("secret-b", "secret-t1", verdict="fail"),
            attempt("secret-a", "secret-t2"), attempt("secret-b", "secret-t2", suite_sha256="c" * 64),
            attempt("secret-a", "secret-t3"), attempt("secret-b", "secret-t3", verdict="unavailable")]}

        def check(ident, week, **changes):
            return {"team": "secret-team", "user": "secret-user", "change": "secret-change", "check": ident,
                    "week": week, "eligible": True, "attempted": True, "outcome": "alert", "adjudication": "defect",
                    "adjudicated_at": 10, "override": False, "accepted": True, "cost_micros": None,
                    "evidence": "observed", **changes}

        first = check("secret-c1", "2026-W01")
        pilot = {"schema": 1, "weeks": [], "checks": [
            first, first, {**first, "adjudication": "clean", "adjudicated_at": 20, "accepted": False},
            check("secret-c2", "2026-W02", accepted=False)]}
        self.record(w, "set", {"analyst": ["alice", "operator"]}, {"reviewer": reviewer, "agents": agents, "pilot": pilot})
        self.discovered(w, "set")
        results = {}
        for kind in ("reviewer", "agents", "pilot"):
            results[kind] = self.remote("alice", w, "set", "look", kind)
            self.assertEqual(self.local(w, "set", "look", kind), results[kind])
            self.assertFalse(results[kind]["enables_model"] or results[kind]["overrides_checks"])
        text = json.dumps(results)
        for hidden in ("secret", "Ticket", "t0", "50 -8"):
            self.assertNotIn(hidden, text)
        r = results["reviewer"]["result"]
        self.assertEqual((r["overlapping_catches"], r["unique_catches"]["review"], r["review_cost_micros"]), (1, 0, None))
        a = results["agents"]
        self.assertEqual((a["sample"], a["denominator"]), (1, 3))
        self.assertEqual(a["result"]["excluded"], {"mismatch_suite_sha256": 1, "unavailable": 1})
        self.assertIsNone(a["result"]["agents"]["agent-1"]["cost_micros"]["total"])
        p = results["pilot"]["result"]
        weeks = p["teams"][0]["weeks"]
        self.assertEqual((p["duplicates_removed"], len(weeks), weeks[1]["retained_users"]), (2, 2, 1))
        self.assertEqual((weeks[0]["false_alerts"], p["teams"][0]["total"]["accepted_changes"]), (1, 0))
        self.assertIsNone(p["teams"][0]["total"]["cost_per_accepted_change_micros"])
        self.record(w, "bad", {"analyst": ["alice", "operator"]}, {"pilot": {**pilot, "checks": [check("x", "secret")]}})
        with self.assertRaisesRegex(RuntimeError, "invalid_comparison") as caught:
            self.local(w, "bad", "look", "pilot")
        self.assertNotIn("secret", str(caught.exception))
        with self.assertRaisesRegex(RuntimeError, "comparison_unavailable"):
            self.remote("alice", w, "bad", "look", "agents")
        with self.assertRaisesRegex(RuntimeError, "workflow_unavailable"):
            self.remote("bob", w, "set", "look", "pilot")
        self.assertFalse((self.factory / "native-state").exists())


class HostTests(NativeCase):
    def test_uos_n11_stored_host_evidence_is_classified_and_redacted(self):
        from native_fixture import REFERENCE
        from scripts import check_verification_run
        from test_verifier_image import inventory
        w = "host-evidence"
        self.resident("factory.submit", "probe", REFERENCE)
        receipt = json.loads((self.factory / "verification/receipts/probe.json").read_text())
        runtime = json.loads(receipt["payload"])["runtime"]
        checks = [{"name": name, "passed": True, "cleanup": "clear"} for name in check_verification_run.FULL_STAGES]
        run = {"suite": "full", "backend": "docker", "image_id": "sha256:img", "checks": checks, "passed": True}
        manifest = {"os": "linux", "architecture": "x86_64", "revision": "a" * 40, "image_id": "sha256:img",
                    "backend": "docker", "daemon": "/run/secret.sock", "account_separation": "secret-account",
                    "container_uid": "10001", "simulated": True}
        roles = {"inspector": ["alice", "operator"], "caller": ["bob"]}

        def look(ref, **changes):
            self.record(w, ref, roles, {"run": run, "manifest": manifest, "inventory": inventory(),
                                        "runtime": runtime, **changes})
            result = self.remote("alice", w, ref, "look", "status")
            self.assertEqual(self.local(w, ref, "look", "status"), result)
            self.assertEqual(result["live_operations"], 0)
            for hidden in ("secret.", "secret-", "\"secret\"", "/run", "/usr", "10001"):
                self.assertNotIn(hidden, json.dumps(result))
            return result

        self.assertEqual(look("sim")["evidence"], "simulated")
        self.assertEqual(self.remote("bob", w, "sim", "look", "status"), {"ready": False})
        self.assertFalse(native.ready(self.paired("bob"), w, "sim")["ready"])
        real = {**manifest, "simulated": False}
        self.assertEqual(look("fmt", manifest=real)["evidence"], "format_validated")
        seen = {"observer": "secret-observer", "image_id": "sha256:img", "runtime": runtime, "isolation": True,
                "cleanup": "clear", "host_separation": True}
        self.assertEqual(look("obs", manifest=real, observation=seen)["evidence"], "observed")
        self.assertEqual(self.remote("bob", w, "obs", "look", "status"), {"ready": True})
        self.discovered(w, "obs")
        cases = [
            ({"run": {**run, "image_id": "sha256:other"}}, "changed_image"),
            ({"manifest": {**manifest, "architecture": "aarch64"}}, "unsupported_host"),
            ({"manifest": {**manifest, "account_separation": "10001"}}, "uid_is_not_separation"),
            ({"run": {**run, "checks": checks[:3]}}, "incomplete_suite"),
            ({"inventory": inventory(files=[])}, "missing_binary"),
            ({"inventory": inventory(privileged=True)}, "default_privilege"),
            ({"inventory": inventory(env={"USELESS_VERIFIER": "1", "API_TOKEN": "secret"})}, "secret_env"),
            ({"runtime": "0" * 64}, "runtime_changed"),
            ({"manifest": real, "observation": {**seen, "host_separation": False}}, "observation_mismatch"),
        ]
        for index, (change, reason) in enumerate(cases):
            result = look(f"case{index}", **change)
            self.assertEqual(result["evidence"], "blocked")
            self.assertIn(reason, result["missing"])
        self.assertFalse((self.factory / "native-state").exists())
