"""Checks for de-identified pilot summaries."""
import contextlib
import importlib.util
import io
import json
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location("pilot_summary", ROOT / "scripts" / "pilot_summary.py")
pilot = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(pilot)


def check(name, **changes):
    row = {"team": "acme-secret", "user": "alice-secret", "change": "pr-" + name, "check": "chk-" + name,
           "week": "2026-W10", "eligible": True, "attempted": True, "outcome": "pass",
           "adjudication": "clean", "adjudicated_at": 1, "override": False, "accepted": True,
           "cost_micros": 100, "evidence": "observed"}
    row.update(changes)
    return row


def week(team="acme-secret", when="2026-W10", support=5, setup=600, evidence="observed"):
    return {"team": team, "week": when, "support_minutes": support,
            "setup_to_result_seconds": setup, "evidence": evidence}


def run(checks, weeks=()):
    return pilot.summarize({"schema": 1, "checks": list(checks), "weeks": list(weeks)})


class PilotSummaryTests(unittest.TestCase):
    def test_uos_a10_counts_two_teams_repeat_weeks_and_duplicates(self):
        first = check("a", outcome="alert", adjudication="defect", accepted=False)
        retry = check("a2", change="pr-a", accepted=True, adjudicated_at=2)
        crash = check("b", outcome="failed", adjudication=None, adjudicated_at=None, accepted=False)
        skipped = check("c", attempted=False, outcome=None, adjudication=None, adjudicated_at=None,
                        accepted=None, cost_micros=None)
        later = check("d", week="2026-W11", outcome="alert", override=True, cost_micros=50)
        other = check("e", team="globex-secret", user="bob-secret", accepted=False)
        result = run([first, retry, first, crash, skipped, later, other],
                     [week(), week(when="2026-W11", support=2, setup=None)])
        self.assertEqual(result["duplicates_removed"], 1)
        acme, globex = result["teams"]
        w1, w2 = acme["weeks"]
        self.assertEqual((w1["eligible"], w1["attempted"], w1["unrun"]), (4, 3, 1))
        self.assertEqual((w1["confirmed_catches"], w1["failed_attempts"], w1["precision"]), (1, 1, 1.0))
        self.assertEqual(w1["cost_per_accepted_change_micros"], 300)
        self.assertEqual((w1["support_minutes"], w1["setup_to_result_seconds"]), (5, 600))
        self.assertIsNone(w1["retained_users"])
        self.assertEqual((w2["retained_users"], w2["overrides"], w2["false_alerts_per_clean_check"]), (1, 1, 1.0))
        self.assertEqual(acme["total"]["cost_per_accepted_change_micros"], 175)
        self.assertEqual(acme["total"]["support_minutes"], 7)
        self.assertEqual(globex["total"]["accepted_changes"], 0)
        self.assertEqual(globex["total"]["cost_micros"], 100)
        self.assertIsNone(globex["total"]["cost_per_accepted_change_micros"])
        self.assertIsNone(globex["total"]["support_minutes"])
        shared = json.dumps(result)
        for private in ("secret", "pr-", "chk-", "2026-W"):
            self.assertNotIn(private, shared)
        self.assertFalse(result["validated"])

    def test_uos_a10_missing_pricing_unverified_outcomes_and_late_rejection(self):
        warning = check("a", outcome="alert", adjudication="defect")
        rejected = {**warning, "adjudication": "clean", "adjudicated_at": 9, "accepted": False}
        unpriced = check("b", cost_micros=None)
        open_alert = check("c", outcome="alert", adjudication=None, adjudicated_at=None, accepted=None)
        for order in ([warning, rejected], [rejected, warning]):
            total = run([*order, unpriced, open_alert])["teams"][0]["total"]
            self.assertEqual((total["confirmed_catches"], total["false_alerts"]), (0, 1))
            self.assertEqual(total["unadjudicated_alerts"], 1)
            self.assertEqual(total["precision"], 0.0)
            self.assertEqual(total["false_alerts_per_clean_check"], 0.5)
            self.assertIsNone(total["cost_micros"])
            self.assertIsNone(total["cost_per_accepted_change_micros"])
            self.assertEqual(total["unknown_acceptance"], 1)
        total = run([check("x"), open_alert])["teams"][0]["total"]
        self.assertIsNone(total["cost_per_accepted_change_micros"])
        self.assertIsNone(run([open_alert])["teams"][0]["total"]["precision"])

    def test_uos_a10_excludes_simulations_and_refuses_content(self):
        result = run([check("a", evidence="simulated")], [week(evidence="simulated")])
        self.assertEqual((result["teams"], result["simulated_records_excluded"]), ([], 2))
        for rows in (
            [check("a", source="PRIVATE")],
            [check("a", case="PRIVATE")],
            [check("a"), check("a", cost_micros=7)],
            [check("a", cost_micros=True)],
            [check("a", week="2026-W60")],
            [check("a", outcome="failed")],
        ):
            with self.assertRaises(pilot.SummaryError):
                run(rows)
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "records.json"
            path.write_text(json.dumps({"schema": 1, "checks": [check("a", outcome="PRIVATE")], "weeks": []}))
            errors = io.StringIO()
            with contextlib.redirect_stderr(errors):
                self.assertEqual(pilot.main([str(path)]), 2)
            self.assertNotIn("PRIVATE", errors.getvalue())
