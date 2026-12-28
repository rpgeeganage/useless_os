import importlib.util
import json
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location("agent_comparison", ROOT / "scripts/agent_comparison.py")
comparison = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(comparison)


def attempt(agent, task, verdict="pass", **changes):
    row = {"agent": agent, "task": task, "attempt": 1, "suite_sha256": "a" * 64, "revision": "b" * 40,
           "environment": "container", "time_budget_s": 600, "token_budget": 10000, "verdict": verdict,
           "verified": True, "elapsed_s": 30, "intervention_minutes": 1, "cost_micros": 100}
    row.update(changes)
    return row


def run(*rows):
    return comparison.compare({"schema": 1, "evidence": "fixture", "agents": ["alpha", "beta"],
                               "attempts": list(rows)})


class AgentComparison(unittest.TestCase):
    def test_uos_c01_only_comparable_attempts_enter_paired_score(self):
        report = run(
            attempt("alpha", "shared", "fail"), attempt("alpha", "shared", attempt=2),
            attempt("beta", "shared", "fail", cost_micros=None),
            attempt("alpha", "offline"), attempt("beta", "offline", "unavailable"),
            attempt("alpha", "altered"), attempt("beta", "altered", suite_sha256="c" * 64),
            attempt("alpha", "alone"),
            attempt("beta", "broken", case="HIDDEN"), attempt("alpha", "broken"),
        )
        self.assertEqual((report["tasks"], report["paired_tasks"]), (5, 1))
        self.assertEqual(report["excluded"], {"invalid": 1, "missing": 1, "mismatch_suite_sha256": 1,
                                              "unavailable": 1})
        self.assertEqual(report["invalid_attempts"], 1)
        self.assertEqual(report["pairs"]["only"], {"alpha": 1, "beta": 0})
        alpha, beta = report["agents"]["alpha"], report["agents"]["beta"]
        self.assertEqual(alpha["cost_micros_per_success"], 200)
        self.assertEqual(alpha["elapsed_s"]["total"], 60)
        self.assertEqual(alpha["intervention_minutes"]["total"], 2)
        self.assertIsNone(beta["cost_micros"]["total"])
        self.assertIsNone(beta["cost_micros_per_success"])
        self.assertEqual(beta["cost_micros"]["missing"], 1)
        self.assertIsNone(report["leader"])
        self.assertEqual(report["evidence"], "fixture")
        self.assertFalse(report["field_validated"])
        self.assertNotIn("HIDDEN", json.dumps(report))

    def test_uos_c01_unequal_inputs_cannot_establish_a_leader(self):
        rows = [attempt("alpha", "shared"), attempt("beta", "shared")]
        for i in range(20):
            rows += [attempt("alpha", f"t{i}", token_budget=100000), attempt("beta", f"t{i}", "fail")]
        rows += [attempt("alpha", "win"), attempt("beta", "win", "fail")]
        report = run(*rows)
        self.assertGreater(report["agents"]["alpha"]["raw_passes"], 20)
        self.assertEqual(report["agents"]["alpha"]["verified_successes"], 2)
        self.assertEqual(report["excluded"], {"mismatch_token_budget": 20})
        self.assertIsNone(report["leader"])
        self.assertEqual(run(attempt("alpha", "one"), attempt("beta", "one", "fail"))["leader"], "alpha")
        unpriced = run(attempt("alpha", "one", cost_micros=None), attempt("beta", "one"))
        self.assertIsNone(unpriced["agents"]["alpha"]["cost_micros_per_success"])
        unverified = run(attempt("alpha", "one", verified=False), attempt("beta", "one"))
        self.assertEqual(unverified["excluded"], {"unverified": 1})
