"""Keep the public validation matrix auditable from a source checkout."""
import datetime
import json
from pathlib import Path
import re
import unittest


DOCS = Path(__file__).resolve().parents[1] / "docs"


class ValidationTracker(unittest.TestCase):
    def test_recorded_checks_have_evidence(self):
        names = set()
        for line in (DOCS / "VALIDATION.md").read_text().splitlines():
            if not line.startswith("| ") or line.startswith(("| Check |", "| ---")):
                continue
            name, state, day, criteria, evidence = line[2:-2].split(" | ")
            self.assertTrue(name and criteria)
            self.assertNotIn(name, names)
            names.add(name)
            self.assertIn(state, {"Pending", "In progress", "Partial", "Blocked", "Passed", "Failed"})
            if day != "—":
                self.assertEqual(datetime.date.fromisoformat(day).isoformat(), day)
            if state in {"Passed", "Failed", "Blocked"}:
                self.assertNotEqual(day, "—")
            if state in {"Passed", "Partial", "Failed", "Blocked"} or evidence != "—":
                link = re.fullmatch(r"\[[^]]+\]\(([\w/-]+\.(?:md|json))\)", evidence)
                self.assertIsNotNone(link, line)
                self.assertTrue((DOCS / link[1]).is_file())
        self.assertTrue({"Independent onboarding", "OpenShell gateway", "Kata microVM",
                         "Raspberry Pi boot and pairing"} <= names)

    def test_continuity_evidence_is_scoped_to_disposable_local_trials(self):
        report = json.loads((DOCS / "validation/continuity.json").read_text())
        self.assertIs(report["scripted"], True)
        self.assertIs(report["external_writes"], False)
        self.assertEqual((report["independent_trials"], report["physical_trials"]), (0, 0))
        expected = {
            "scripts/continuity_smoke.py": {"stale_promotion_refused", "revoked_history_refused",
                                             "fault_rollback", "one_approved_repair"},
            "scripts/service_smoke.py": {"recover_committed_receipt", "failed_health_rollback",
                                          "duplicate_write", "stop_under_resource_pressure", "signed_record_restore",
                                          "canary_request_deduplication", "low_traffic_rollback", "low_traffic_pause",
                                          "paused_gauge", "schema_mismatch_refused", "signed_slot_rotation"},
            "scripts/maturity_smoke.py": {"prepared_owner_draft", "api_starter", "escaped_html_starter",
                                          "batch_starter", "scheduled_starter", "unavailable_dependency_blocked"},
        }
        checks = {row["script"]: row["passed"] for row in report["checks"]}
        self.assertEqual(checks.keys(), expected.keys())
        for script, required in expected.items():
            self.assertTrue((DOCS.parent / script).is_file())
            self.assertTrue(required.issubset(checks[script]), script)
        recorded = [row for row in (DOCS / "VALIDATION.md").read_text().splitlines()
                    if "(validation/continuity.json)" in row]
        self.assertEqual(len(recorded), len(expected))
        self.assertTrue(all(f"| Passed | {report['checked']} |" in row for row in recorded))

    def test_local_suite_evidence(self):
        report = json.loads((DOCS / "validation/docker.json").read_text())
        self.assertEqual((report["suite"], report["backend"]), ("full", "docker"))
        self.assertIs(report["passed"], True)
        self.assertIs(report["vm_attestation"], False)
        self.assertEqual([row["name"] for row in report["checks"]],
                         ["onboarding", "isolation", "failure-gate", "lifecycle",
                          "repair-recovery-evidence", "five-builders"])
        for row in report["checks"]:
            self.assertIs(row["passed"], True)
        first = report["checks"][0]
        self.assertEqual((first["answer"], first["cleanup"], first["pairings"]), ("42", "clear", 1))
        self.assertIs(first["reconnected"], True)

    def test_fixtures_do_not_claim_independent_trials(self):
        runs = json.loads((DOCS / "validation/controller.json").read_text())
        self.assertEqual([row["scenario"] for row in runs["projects"]],
                         ["bug", "feature", "migration", "regression"])
        self.assertTrue(all(row["verified"] and row["cleanup"]=="clear" for row in runs["projects"]))
        self.assertTrue(runs["original_regression_blocked"] and runs["coverage_gate_rejected"])
        self.assertTrue(runs["delivery"]["rollback"])
        self.assertFalse(runs["independent"])
        self.assertEqual(runs["physical_devices"], 0)
        repeated = json.loads((DOCS / "validation/repeated.json").read_text())
        self.assertTrue(repeated["passed"] and repeated["checks"][0]["scripted"])
        self.assertFalse(repeated["checks"][0]["independent"])
        self.assertEqual(len(repeated["checks"][0]["trial_ms"]), 3)
