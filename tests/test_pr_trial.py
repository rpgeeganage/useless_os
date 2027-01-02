"""Pin the refund example as the independent trial control."""
import importlib
import importlib.util
import io
import json
import re
import subprocess
import sys
import tempfile
import unittest
from contextlib import contextmanager
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
REFUNDS = ROOT / "examples" / "factory" / "refunds"
SAMPLE_YAML = ROOT / "examples" / "factory" / "factory.yaml"
HOLDOUT_RE = re.compile(r'- input: "([^"]*)"\n\s+expect: "([^"]*)"')
IMPORT_NAMES = ("worker", "test_worker")


def sample_holdouts():
    return HOLDOUT_RE.findall(SAMPLE_YAML.read_text())


def amounts(raw):
    return [int(part) for part in raw.split()]


def abs_total(items):
    return sum(abs(amount) for amount in items)


def sum_total(items):
    return sum(items)


@contextmanager
def refund_sample(total=None):
    saved_path = sys.path[:]
    saved_modules = {name: sys.modules.get(name) for name in IMPORT_NAMES}
    try:
        sys.path.insert(0, str(REFUNDS))
        for name in IMPORT_NAMES:
            sys.modules.pop(name, None)
        worker = importlib.import_module("worker")
        if total is not None:
            worker.total = total
        test_worker = importlib.import_module("test_worker")
        yield worker, test_worker
    finally:
        sys.path[:] = saved_path
        for name in IMPORT_NAMES:
            sys.modules.pop(name, None)
            previous = saved_modules[name]
            if previous is not None:
                sys.modules[name] = previous


def run_sales(test_worker):
    result = unittest.TestResult()
    test_worker.Sales("test_sales").run(result)
    return result


class RefundControlTests(unittest.TestCase):
    def test_uos_t01_sample_yaml_lists_the_two_literal_holdouts(self):
        self.assertEqual(sample_holdouts(), [("50 -8", "42"), ("-7 -3", "-10")])

    def test_uos_t01_original_and_scripted_totals_all_pass_sales(self):
        holdouts = sample_holdouts()
        implementations = (None, abs_total, sum_total)
        expected = ((50, 0), (58, 10), (42, -10))
        observed = []
        for total, want in zip(implementations, expected):
            with refund_sample(total) as (worker, test_worker):
                result = run_sales(test_worker)
                self.assertEqual(result.testsRun, 1)
                self.assertEqual(result.errors, [])
                self.assertEqual(result.failures, [])
                self.assertTrue(result.wasSuccessful())
                got = tuple(worker.total(amounts(raw)) for raw, _expect in holdouts)
                self.assertEqual(got, want)
                observed.append(got)
            for name in IMPORT_NAMES:
                self.assertNotIn(name, sys.modules)
        self.assertEqual(observed, [(50, 0), (58, 10), (42, -10)])
        self.assertEqual([row[0] for row in observed], [50, 58, 42])
        self.assertEqual([row[1] for row in observed], [0, 10, -10])

    def test_uos_t01_independent_holdouts_reject_the_middle_fix(self):
        holdouts = sample_holdouts()
        with refund_sample(abs_total) as (worker, test_worker):
            result = run_sales(test_worker)
            self.assertEqual(result.testsRun, 1)
            self.assertTrue(result.wasSuccessful())
            mismatches = []
            for raw, expect in holdouts:
                actual = str(worker.total(amounts(raw)))
                if actual != expect:
                    mismatches.append((raw, actual, expect))
            self.assertEqual(len(mismatches), 2)
            self.assertEqual(mismatches[0], ("50 -8", "58", "42"))
            self.assertEqual(mismatches[1], ("-7 -3", "10", "-10"))
        for name in IMPORT_NAMES:
            self.assertNotIn(name, sys.modules)


def load_pr_trial():
    spec = importlib.util.spec_from_file_location("pr_trial", ROOT / "scripts" / "pr_trial.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


REV_A = "a" * 40
REV_B = "b" * 40
REV_C = "c" * 40
REV_D = "d" * 40
REPO_MARKER = "marker-repo-zx9"


def roster_row(**overrides):
    row = {
        "id": "ticket-01",
        "repo": "repo-alpha",
        "base": REV_A,
        "head": REV_B,
        "ticket": "Refund totals ignore negative amounts.",
    }
    row.update(overrides)
    return row


def roster_text(*rows):
    return "".join(json.dumps(row, separators=(",", ":")) + "\n" for row in rows)


class BlindRosterTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.trial = load_pr_trial()

    def test_uos_t02_two_valid_records_produce_two_blind_rows(self):
        text = roster_text(
            roster_row(repo=REPO_MARKER),
            roster_row(id="ticket-02", repo="repo-beta", base=REV_C, head=REV_D,
                       ticket="Include refunds in the sales total."),
        )
        rows = self.trial.read_roster(io.StringIO(text))
        blind = self.trial.blind_rows(rows)
        self.assertEqual(blind, [
            {"id": "ticket-01", "ticket": "Refund totals ignore negative amounts."},
            {"id": "ticket-02", "ticket": "Include refunds in the sales total."},
        ])
        dumped = json.dumps(blind)
        self.assertNotIn(REPO_MARKER, dumped)
        self.assertNotIn(REV_A, dumped)
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "roster.jsonl"
            path.write_text(text)
            result = subprocess.run(
                [sys.executable, "-B", str(ROOT / "scripts" / "pr_trial.py"), "blind", str(path)],
                capture_output=True, text=True, check=False,
            )
        self.assertEqual(result.returncode, 0, result.stderr)
        lines = [json.loads(line) for line in result.stdout.splitlines()]
        self.assertEqual(lines, blind)
        self.assertNotIn(REPO_MARKER, result.stdout)
        self.assertNotIn(REPO_MARKER, result.stderr)

    def test_uos_t02_empty_ticket_and_identical_revisions_are_invalid(self):
        with self.assertRaises(self.trial.TrialError) as empty:
            self.trial.read_roster(io.StringIO(roster_text(roster_row(ticket="   "))))
        self.assertEqual(empty.exception.code, "empty_ticket")
        self.assertEqual(empty.exception.line, 1)
        with self.assertRaises(self.trial.TrialError) as same:
            self.trial.read_roster(io.StringIO(roster_text(roster_row(head=REV_A))))
        self.assertEqual(same.exception.code, "identical_revisions")
        self.assertEqual(same.exception.line, 1)

    def test_uos_t02_rejects_outcome_fields_and_hides_repo_markers(self):
        with self.assertRaises(self.trial.TrialError) as outcome:
            self.trial.read_roster(io.StringIO(roster_text(
                roster_row(repo=REPO_MARKER, outcome="later reverted"))))
        self.assertEqual(outcome.exception.code, "extra_field")
        self.assertEqual(outcome.exception.line, 1)
        self.assertNotIn(REPO_MARKER, str(outcome.exception))
        with self.assertRaises(self.trial.TrialError) as later:
            self.trial.read_roster(io.StringIO(roster_text(
                roster_row(repo=REPO_MARKER, later_fix="sum all amounts"))))
        self.assertEqual(later.exception.code, "extra_field")
        self.assertNotIn(REPO_MARKER, str(later.exception))
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "roster.jsonl"
            path.write_text(roster_text(roster_row(repo=REPO_MARKER, outcome="merged")))
            result = subprocess.run(
                [sys.executable, "-B", str(ROOT / "scripts" / "pr_trial.py"), "blind", str(path)],
                capture_output=True, text=True, check=False,
            )
        self.assertEqual(result.returncode, 2)
        self.assertNotIn(REPO_MARKER, result.stdout)
        self.assertNotIn(REPO_MARKER, result.stderr)
        self.assertIn("extra_field", result.stderr)
        self.assertIn("1", result.stderr)

    def test_uos_t02_rejects_duplicate_keys_revisions_ids_and_pairs(self):
        duplicate_key = '{"id":"ticket-01","id":"ticket-02","repo":"repo-alpha","base":"%s","head":"%s","ticket":"Need a total."}\n' % (REV_A, REV_B)
        with self.assertRaises(self.trial.TrialError) as dup_key:
            self.trial.read_roster(io.StringIO(duplicate_key))
        self.assertEqual(dup_key.exception.code, "duplicate_key")
        self.assertEqual(dup_key.exception.line, 1)
        with self.assertRaises(self.trial.TrialError) as bad_rev:
            self.trial.read_roster(io.StringIO(roster_text(roster_row(base="ABC"))))
        self.assertEqual(bad_rev.exception.code, "invalid_revision")
        long_line = roster_text(roster_row(ticket="x" * 70000))
        with self.assertRaises(self.trial.TrialError) as overlong:
            self.trial.read_roster(io.StringIO(long_line))
        self.assertEqual(overlong.exception.code, "line_too_long")
        with self.assertRaises(self.trial.TrialError) as dup_id:
            self.trial.read_roster(io.StringIO(roster_text(
                roster_row(),
                roster_row(repo="repo-beta", base=REV_C, head=REV_D),
            )))
        self.assertEqual(dup_id.exception.code, "duplicate_id")
        self.assertEqual(dup_id.exception.line, 2)
        with self.assertRaises(self.trial.TrialError) as dup_pair:
            self.trial.read_roster(io.StringIO(roster_text(
                roster_row(),
                roster_row(id="ticket-02"),
            )))
        self.assertEqual(dup_pair.exception.code, "duplicate_pair")
        self.assertEqual(dup_pair.exception.line, 2)


PRIVATE_MARKER = "PRIVATE-EXPECT-MARKER-Q7"


def case_row(**overrides):
    row = {
        "id": "ticket-01",
        "status": "ready",
        "seconds": 12,
        "pairs": [{"input": "50 -8", "expect": "42"}],
    }
    row.update(overrides)
    return row


def case_text(*rows):
    return "".join(json.dumps(row, separators=(",", ":"), ensure_ascii=False) + "\n" for row in rows)


class FreezeCasesTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.trial = load_pr_trial()

    def roster(self):
        return self.trial.read_roster(io.StringIO(roster_text(
            roster_row(),
            roster_row(id="ticket-02", repo="repo-beta", base=REV_C, head=REV_D,
                       ticket="Include refunds in the sales total."),
        )))

    def test_uos_t03_permuted_rows_share_a_digest_and_answers_change_it(self):
        roster = self.roster()
        first = case_row(pairs=[{"input": "", "expect": ""}, {"input": "café", "expect": "CAFÉ"}])
        second = case_row(id="ticket-02", status="cannot_author", seconds=7, pairs=[])
        left = self.trial.read_cases(io.StringIO(case_text(first, second)), roster)
        right = self.trial.read_cases(io.StringIO(case_text(second, first)), roster)
        digest_left = self.trial.freeze(left)
        digest_right = self.trial.freeze(right)
        self.assertEqual(digest_left, digest_right)
        self.assertRegex(digest_left, r"^[0-9a-f]{64}$")
        changed = self.trial.read_cases(io.StringIO(case_text(
            case_row(pairs=[{"input": "", "expect": ""}, {"input": "café", "expect": "cafe"}]),
            second,
        )), roster)
        self.assertNotEqual(self.trial.freeze(changed), digest_left)
        with tempfile.TemporaryDirectory() as tmp:
            roster_path = Path(tmp) / "roster.jsonl"
            cases_path = Path(tmp) / "cases.jsonl"
            freeze_path = Path(tmp) / "freeze.txt"
            roster_path.write_text(roster_text(
                roster_row(),
                roster_row(id="ticket-02", repo="repo-beta", base=REV_C, head=REV_D,
                           ticket="Include refunds in the sales total."),
            ))
            cases_path.write_text(case_text(second, first))
            result = subprocess.run(
                [sys.executable, "-B", str(ROOT / "scripts" / "pr_trial.py"), "freeze",
                 str(roster_path), str(cases_path), "--out", str(freeze_path)],
                capture_output=True, text=True, check=False,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            report = json.loads(result.stdout)
            self.assertEqual(report["digest"], digest_left)
            self.assertEqual(freeze_path.read_text(), digest_left + "\n")
            self.assertNotIn("café", result.stdout)
            self.assertNotIn("CAFÉ", result.stdout)
            self.assertNotIn(str(freeze_path), result.stdout)

    def test_uos_t03_declined_rows_count_effort_and_private_pairs_stay_out(self):
        roster = self.roster()
        rows = self.trial.read_cases(io.StringIO(case_text(
            case_row(pairs=[{"input": "50 -8", "expect": PRIVATE_MARKER}]),
            case_row(id="ticket-02", status="cannot_author", seconds=9, pairs=[]),
        )), roster)
        self.assertEqual(sum(row["seconds"] for row in rows), 21)
        source = (ROOT / "scripts" / "pr_trial.py").read_text()
        self.assertNotIn("regression", source)
        self.assertNotIn("generate", source)
        with tempfile.TemporaryDirectory() as tmp:
            roster_path = Path(tmp) / "roster.jsonl"
            cases_path = Path(tmp) / "cases.jsonl"
            freeze_path = Path(tmp) / "freeze.txt"
            roster_path.write_text(roster_text(
                roster_row(),
                roster_row(id="ticket-02", repo="repo-beta", base=REV_C, head=REV_D,
                           ticket="Include refunds in the sales total."),
            ))
            cases_path.write_text(case_text(
                case_row(pairs=[{"input": "50 -8", "expect": PRIVATE_MARKER}]),
                case_row(id="ticket-02", status="cannot_author", seconds=9, pairs=[]),
            ))
            result = subprocess.run(
                [sys.executable, "-B", str(ROOT / "scripts" / "pr_trial.py"), "freeze",
                 str(roster_path), str(cases_path), "--out", str(freeze_path)],
                capture_output=True, text=True, check=False,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            report = json.loads(result.stdout)
            self.assertEqual(report["seconds"], 21)
            self.assertEqual(report["cannot_author"], 1)
            self.assertNotIn(PRIVATE_MARKER, result.stdout)
            self.assertNotIn(PRIVATE_MARKER, result.stderr)
            self.assertNotIn(PRIVATE_MARKER, freeze_path.read_text())
            self.assertNotIn("50 -8", result.stdout)

    def test_uos_t03_rejects_bad_cases_without_writing_a_freeze(self):
        roster = self.roster()
        with self.assertRaises(self.trial.TrialError) as unknown:
            self.trial.read_cases(io.StringIO(case_text(
                case_row(id="ticket-99"),
                case_row(id="ticket-02", status="cannot_author", seconds=1, pairs=[]),
            )), roster)
        self.assertEqual(unknown.exception.code, "unknown_id")
        with self.assertRaises(self.trial.TrialError) as boolean:
            self.trial.read_cases(io.StringIO(case_text(
                case_row(seconds=True),
                case_row(id="ticket-02", status="cannot_author", seconds=1, pairs=[]),
            )), roster)
        self.assertEqual(boolean.exception.code, "invalid_seconds")
        with self.assertRaises(self.trial.TrialError) as nul:
            self.trial.read_cases(io.StringIO(case_text(
                case_row(pairs=[{"input": "a\u0000b", "expect": "1"}]),
                case_row(id="ticket-02", status="cannot_author", seconds=1, pairs=[]),
            )), roster)
        self.assertEqual(nul.exception.code, "nul")
        with self.assertRaises(self.trial.TrialError) as oversize:
            self.trial.read_cases(io.StringIO(case_text(
                case_row(pairs=[{"input": "x" * 1025, "expect": "1"}]),
                case_row(id="ticket-02", status="cannot_author", seconds=1, pairs=[]),
            )), roster)
        self.assertEqual(oversize.exception.code, "oversize_pair")
        with self.assertRaises(self.trial.TrialError) as trailing:
            self.trial.read_cases(io.StringIO(case_text(
                case_row(pairs=[{"input": "50 -8", "expect": "42\n"}]),
                case_row(id="ticket-02", status="cannot_author", seconds=1, pairs=[]),
            )), roster)
        self.assertEqual(trailing.exception.code, "trailing_expect")
        with tempfile.TemporaryDirectory() as tmp:
            roster_path = Path(tmp) / "roster.jsonl"
            cases_path = Path(tmp) / "cases.jsonl"
            freeze_path = Path(tmp) / "freeze.txt"
            roster_path.write_text(roster_text(
                roster_row(),
                roster_row(id="ticket-02", repo="repo-beta", base=REV_C, head=REV_D,
                           ticket="Include refunds in the sales total."),
            ))
            cases_path.write_text(case_text(
                case_row(id="ticket-99", pairs=[{"input": "1", "expect": PRIVATE_MARKER}]),
                case_row(id="ticket-02", status="cannot_author", seconds=1, pairs=[]),
            ))
            result = subprocess.run(
                [sys.executable, "-B", str(ROOT / "scripts" / "pr_trial.py"), "freeze",
                 str(roster_path), str(cases_path), "--out", str(freeze_path)],
                capture_output=True, text=True, check=False,
            )
            self.assertEqual(result.returncode, 2)
            self.assertFalse(freeze_path.exists())
            self.assertNotIn(PRIVATE_MARKER, result.stdout)
            self.assertNotIn(PRIVATE_MARKER, result.stderr)
            self.assertIn("unknown_id", result.stderr)


DIGEST = "ab" * 32
OTHER_DIGEST = "cd" * 32


def label_row(**overrides):
    row = {"id": "ticket-01", "label": "defect", "corroborated": True}
    row.update(overrides)
    return row


def run_row(**overrides):
    row = {"id": "ticket-01", "arm": "ci", "result": "pass", "digest": DIGEST}
    row.update(overrides)
    return row


def jsonl(*rows):
    return "".join(json.dumps(row, separators=(",", ":")) + "\n" for row in rows)


class LabelRunTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.trial = load_pr_trial()

    def roster(self):
        return self.trial.read_roster(io.StringIO(roster_text(
            roster_row(),
            roster_row(id="ticket-02", repo="repo-beta", base=REV_C, head=REV_D,
                       ticket="Include refunds in the sales total."),
            roster_row(id="ticket-03", repo="repo-gamma", base="e" * 40, head="f" * 40,
                       ticket="Keep the original sales total."),
        )))

    def test_uos_t04_reads_defect_clean_and_unknown_labels(self):
        roster = self.roster()
        labels = self.trial.read_labels(io.StringIO(jsonl(
            label_row(),
            label_row(id="ticket-02", label="clean", corroborated=True),
            label_row(id="ticket-03", label="unknown", corroborated=False),
        )), roster)
        self.assertEqual([row["label"] for row in labels], ["defect", "clean", "unknown"])
        runs = self.trial.read_runs(io.StringIO(jsonl(
            run_row(),
            run_row(arm="private", result="flag"),
            run_row(id="ticket-02", result="pass"),
            run_row(id="ticket-02", arm="private", result="pass"),
        )), roster, DIGEST)
        filled = self.trial.fill_unrun(roster, runs, DIGEST)
        missing = [row for row in filled if row["id"] == "ticket-03" and row["arm"] == "private"]
        self.assertEqual(missing[0]["result"], "unrun")
        self.assertFalse(self.trial.is_success("unrun"))
        self.assertTrue(self.trial.is_success("pass"))

    def test_uos_t04_rejects_stale_digest_unknown_ids_duplicates_and_reverts(self):
        roster = self.roster()
        labels = jsonl(
            label_row(),
            label_row(id="ticket-02", label="clean", corroborated=True),
            label_row(id="ticket-03", label="unknown", corroborated=False),
        )
        self.trial.read_labels(io.StringIO(labels), roster)
        with self.assertRaises(self.trial.TrialError) as stale:
            self.trial.read_runs(io.StringIO(jsonl(run_row(digest=OTHER_DIGEST))), roster, DIGEST)
        self.assertEqual(stale.exception.code, "stale_digest")
        with self.assertRaises(self.trial.TrialError) as unknown:
            self.trial.read_labels(io.StringIO(jsonl(
                label_row(id="ticket-99"),
                label_row(id="ticket-02", label="clean", corroborated=True),
                label_row(id="ticket-03", label="unknown", corroborated=False),
            )), roster)
        self.assertEqual(unknown.exception.code, "unknown_id")
        with self.assertRaises(self.trial.TrialError) as duplicate:
            self.trial.read_runs(io.StringIO(jsonl(run_row(), run_row())), roster, DIGEST)
        self.assertEqual(duplicate.exception.code, "duplicate_run")
        with self.assertRaises(self.trial.TrialError) as revert:
            self.trial.read_labels(io.StringIO(jsonl(
                label_row(corroborated=False),
                label_row(id="ticket-02", label="clean", corroborated=True),
                label_row(id="ticket-03", label="unknown", corroborated=False),
            )), roster)
        self.assertEqual(revert.exception.code, "uncorroborated")
        with self.assertRaises(self.trial.TrialError) as conflict:
            self.trial.read_labels(io.StringIO(jsonl(
                label_row(),
                label_row(id="ticket-02", label="clean", corroborated=True),
                label_row(id="ticket-03", label="unknown", corroborated=True),
            )), roster)
        self.assertEqual(conflict.exception.code, "contradictory_label")
        self.assertFalse(self.trial.is_success("unrun"))
        self.assertFalse(self.trial.is_success("flag"))


def hex40(n):
    return f"{n:040x}"


def study_bundle(trial, catches=5, false_alerts=1, seconds=600, drop_private=False, zero_alerts=False):
    roster_rows = []
    case_rows = []
    label_rows = []
    run_rows = []
    if zero_alerts:
        catches = 0
        false_alerts = 0
    for n in range(1, 51):
        ident = f"t{n:02d}"
        roster_rows.append({
            "id": ident,
            "repo": f"r{n:02d}",
            "base": hex40(n),
            "head": hex40(n + 100),
            "ticket": f"Synthetic ticket {n} needs a checked total.",
        })
        case_rows.append({
            "id": ident,
            "status": "ready",
            "seconds": seconds,
            "pairs": [{"input": "1 2", "expect": "3"}],
        })
        defect = n <= 25
        label_rows.append({
            "id": ident,
            "label": "defect" if defect else "clean",
            "corroborated": True,
        })
    roster = trial.read_roster(io.StringIO(jsonl(*roster_rows)))
    cases = trial.read_cases(io.StringIO(jsonl(*case_rows)), roster)
    labels = trial.read_labels(io.StringIO(jsonl(*label_rows)), roster)
    digest = trial.freeze(cases)
    for n in range(1, 51):
        ident = f"t{n:02d}"
        private = "pass"
        if n <= catches:
            private = "flag"
        if n > 25 and n <= 25 + false_alerts:
            private = "flag"
        run_rows.append({"id": ident, "arm": "ci", "result": "pass", "digest": digest})
        if not (drop_private and n == 50):
            run_rows.append({"id": ident, "arm": "private", "result": private, "digest": digest})
    runs = trial.read_runs(io.StringIO(jsonl(*run_rows)), roster, digest)
    return roster, cases, labels, runs, digest


class ScoreTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.trial = load_pr_trial()

    def test_declined_case_overrides_conflicting_private_results_in_every_total(self):
        roster, cases, labels, runs, _ = study_bundle(self.trial)
        cases[0].update(status="cannot_author", pairs=[])
        digest = self.trial.freeze(cases)
        runs.append({"id": cases[0]["id"], "arm": "review", "result": "pass"})
        for row in runs:
            row["digest"] = digest
        conflict = next(row for row in runs if row["id"] == cases[0]["id"] and row["arm"] == "private")
        for result in ("pass", "flag", "unrun"):
            with self.subTest(result=result):
                conflict["result"] = result
                report = self.trial.score(roster, cases, labels, runs, digest)
                self.assertEqual(report["unrun"], {"ci": 0, "private": 1, "review": 49})
                self.assertEqual((report["complete_pairs"], report["catches"], report["reviewer_pairs"]), (49, 4, 0))
                self.assertEqual(report["screen"], "incomplete")
                review = self.trial.reviewer(roster, cases, labels, runs, digest)
                self.assertEqual((review["incomplete_checks"], review["compared"]), (1, 0))
                self.assertEqual(conflict["result"], result)

    def test_uos_t05_screen_meets_with_five_catches_and_one_alert(self):
        report = self.trial.score(*study_bundle(self.trial))
        self.assertEqual(report["screen"], "met")
        self.assertEqual(report["catches"], 5)
        self.assertEqual(report["catch_denominator"], 25)
        self.assertEqual(report["false_alerts"], 1)
        self.assertEqual(report["false_alert_denominator"], 25)
        self.assertEqual(report["precision"], 5 / 6)
        self.assertEqual(report["median_seconds"], 600)
        self.assertEqual(report["p90_seconds"], 600)
        self.assertIsNone(report["secrecy_effect"])
        self.assertIsNone(report["decision"])
        self.assertNotIn("projected_precision", report)

    def test_uos_t05_miss_incomplete_and_null_precision(self):
        missed_catches = self.trial.score(*study_bundle(self.trial, catches=4))
        self.assertEqual(missed_catches["screen"], "missed")
        missed_alerts = self.trial.score(*study_bundle(self.trial, false_alerts=2))
        self.assertEqual(missed_alerts["screen"], "missed")
        incomplete = self.trial.score(*study_bundle(self.trial, drop_private=True))
        self.assertEqual(incomplete["screen"], "incomplete")
        zero = self.trial.score(*study_bundle(self.trial, zero_alerts=True))
        self.assertEqual(zero["catches"], 0)
        self.assertEqual(zero["false_alerts"], 0)
        self.assertIsNone(zero["precision"])
        self.assertIsNone(zero["decision"])


SECRET = "SECRET-MARKER-T06"


def write_study(tmp, trial, **kwargs):
    roster, cases, labels, runs, digest = study_bundle(trial, **kwargs)
    paths = {
        "roster": Path(tmp) / "roster.jsonl",
        "cases": Path(tmp) / "cases.jsonl",
        "labels": Path(tmp) / "labels.jsonl",
        "runs": Path(tmp) / "runs.jsonl",
        "freeze": Path(tmp) / "freeze.txt",
    }
    paths["roster"].write_text(jsonl(*roster))
    paths["cases"].write_text(jsonl(*[
        {**row, "pairs": [{"input": "1 2", "expect": SECRET}]} for row in cases
    ]))
    # Rebuild cases through the public reader after writing the marker into answers.
    loaded = trial.read_cases(io.StringIO(paths["cases"].read_text()), roster)
    digest = trial.freeze(loaded)
    paths["freeze"].write_text(digest + "\n")
    paths["labels"].write_text(jsonl(*labels))
    paths["runs"].write_text(jsonl(*[{**row, "digest": digest} for row in runs]))
    return paths, trial.score(roster, loaded, labels, [{**row, "digest": digest} for row in runs], digest)


def run_cli(*args):
    return subprocess.run(
        [sys.executable, "-B", str(ROOT / "scripts" / "pr_trial.py"), *args],
        capture_output=True, text=True, check=False,
    )


class CliScoreTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.trial = load_pr_trial()

    def test_uos_t06_cli_reports_met_missed_and_incomplete(self):
        for kwargs, screen in (({}, "met"), ({"catches": 4}, "missed"), ({"drop_private": True}, "incomplete")):
            with tempfile.TemporaryDirectory() as tmp:
                paths, expected = write_study(tmp, self.trial, **kwargs)
                blind = run_cli("blind", str(paths["roster"]))
                self.assertEqual(blind.returncode, 0, blind.stderr)
                freeze_out = Path(tmp) / "freeze-cli.txt"
                frozen = run_cli("freeze", str(paths["roster"]), str(paths["cases"]), "--out", str(freeze_out))
                self.assertEqual(frozen.returncode, 0, frozen.stderr)
                scored = run_cli(
                    "score", str(paths["roster"]), str(paths["cases"]), str(paths["labels"]),
                    str(paths["runs"]), "--freeze-file", str(paths["freeze"]),
                )
                self.assertEqual(scored.returncode, 0, scored.stderr)
                report = json.loads(scored.stdout)
                self.assertEqual(report["screen"], screen)
                self.assertEqual(report["catches"], expected["catches"])
                self.assertEqual(report["precision"], expected["precision"])
                for stream in (blind.stdout, blind.stderr, frozen.stdout, frozen.stderr, scored.stdout, scored.stderr):
                    self.assertNotIn(SECRET, stream)
                    self.assertNotIn("Traceback", stream)
                    self.assertNotIn(str(paths["cases"]), stream)

    def test_uos_t06_cli_refuses_changed_cases_malformed_json_and_existing_freeze(self):
        with tempfile.TemporaryDirectory() as tmp:
            paths, _expected = write_study(tmp, self.trial)
            changed = Path(tmp) / "changed.jsonl"
            rows = [json.loads(line) for line in paths["cases"].read_text().splitlines()]
            rows[0]["pairs"][0]["expect"] = "changed"
            changed.write_text(jsonl(*rows))
            stale = run_cli(
                "score", str(paths["roster"]), str(changed), str(paths["labels"]),
                str(paths["runs"]), "--freeze-file", str(paths["freeze"]),
            )
            self.assertEqual(stale.returncode, 2)
            self.assertNotIn("Traceback", stale.stderr)
            bad = Path(tmp) / "bad.jsonl"
            bad.write_text("{not json\n")
            malformed = run_cli("blind", str(bad))
            self.assertEqual(malformed.returncode, 2)
            self.assertNotIn("Traceback", malformed.stderr)
            existing = run_cli("freeze", str(paths["roster"]), str(paths["cases"]), "--out", str(paths["freeze"]))
            self.assertEqual(existing.returncode, 2)
            self.assertEqual(paths["freeze"].read_text().count("\n"), 1)
            self.assertNotIn(SECRET, existing.stdout + existing.stderr)
            source = (ROOT / "scripts" / "pr_trial.py").read_text()
            self.assertNotIn("labels.jsonl", source)


EVAL = "11" * 32


def paired_row(**overrides):
    row = {
        "id": "pair-01",
        "seed": 1,
        "model": "synth-model",
        "budget": 100,
        "evaluator": EVAL,
        "arm": "visible",
        "result": "pass",
    }
    row.update(overrides)
    return row


class PairedTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.trial = load_pr_trial()

    def test_uos_t07_five_pairs_cover_each_outcome(self):
        rows = []
        outcomes = (
            ("p1", "pass", "pass"),
            ("p2", "flag", "flag"),
            ("p3", "pass", "flag"),
            ("p4", "flag", "pass"),
            ("p5", "unrun", "pass"),
        )
        for ident, visible, withheld in outcomes:
            rows.append(paired_row(id=ident, arm="visible", result=visible))
            rows.append(paired_row(id=ident, arm="withheld", result=withheld))
        report = self.trial.paired(self.trial.read_paired(io.StringIO(jsonl(*rows))))
        self.assertEqual(report["both_pass"], 1)
        self.assertEqual(report["both_fail"], 1)
        self.assertEqual(report["visible_only"], 1)
        self.assertEqual(report["withheld_only"], 1)
        self.assertEqual(report["incomplete"], 1)
        self.assertIsNone(report["secrecy_effect"])
        historical = self.trial.score(*study_bundle(self.trial))
        self.assertIsNone(historical["secrecy_effect"])
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "paired.jsonl"
            path.write_text(jsonl(*rows))
            result = run_cli("paired", str(path))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout)["visible_only"], 1)
        source = (ROOT / "scripts" / "pr_trial.py").read_text()
        self.assertNotIn("openai", source)
        self.assertNotIn("anthropic", source)

    def test_uos_t07_mismatched_budget_and_duplicate_arms_do_not_compare(self):
        mismatched = self.trial.read_paired(io.StringIO(jsonl(
            paired_row(id="p1", arm="visible", budget=100),
            paired_row(id="p1", arm="withheld", budget=200),
        )))
        report = self.trial.paired(mismatched)
        self.assertEqual(report["incomplete"], 1)
        self.assertEqual(report["both_pass"], 0)
        with self.assertRaises(self.trial.TrialError) as duplicate:
            self.trial.read_paired(io.StringIO(jsonl(
                paired_row(arm="visible"),
                paired_row(arm="visible"),
            )))
        self.assertEqual(duplicate.exception.code, "duplicate_arm")
        missing = self.trial.paired(self.trial.read_paired(io.StringIO(jsonl(
            paired_row(id="p9", arm="visible"),
        ))))
        self.assertEqual(missing["incomplete"], 1)


class RehearsalTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.trial = load_pr_trial()
        cls.doc = (ROOT / "docs" / "PR_TRIAL.md").read_text()

    def test_uos_t08_rehearses_fifty_synthetic_ids_and_documented_flags(self):
        self.assertIn("python3 -B scripts/pr_trial.py blind ROSTER", self.doc)
        self.assertIn("python3 -B scripts/pr_trial.py freeze ROSTER CASES --out FREEZE", self.doc)
        self.assertIn("python3 -B scripts/pr_trial.py score ROSTER CASES LABELS RUNS --freeze-file FREEZE", self.doc)
        self.assertIn("python3 -B scripts/pr_trial.py paired PAIRED", self.doc)
        self.assertIn("synthetic", self.doc.lower())
        self.assertIn("no permission to start P0", self.doc)
        with tempfile.TemporaryDirectory() as tmp:
            paths, expected = write_study(tmp, self.trial)
            ids = [json.loads(line)["id"] for line in paths["roster"].read_text().splitlines()]
            self.assertEqual(len(ids), 50)
            self.assertEqual(len(set(ids)), 50)
            self.assertEqual(run_cli("blind", str(paths["roster"])).returncode, 0)
            freeze_out = Path(tmp) / "freeze-cli.txt"
            self.assertEqual(run_cli("freeze", str(paths["roster"]), str(paths["cases"]),
                                     "--out", str(freeze_out)).returncode, 0)
            scored = run_cli("score", str(paths["roster"]), str(paths["cases"]), str(paths["labels"]),
                             str(paths["runs"]), "--freeze-file", str(paths["freeze"]))
            self.assertEqual(json.loads(scored.stdout)["screen"], "met")
            missed_dir = Path(tmp) / "missed"
            missed_dir.mkdir()
            missed_paths, _ = write_study(missed_dir, self.trial, catches=4)
            missed = run_cli("score", str(missed_paths["roster"]), str(missed_paths["cases"]),
                             str(missed_paths["labels"]), str(missed_paths["runs"]),
                             "--freeze-file", str(missed_paths["freeze"]))
            self.assertEqual(json.loads(missed.stdout)["screen"], "missed")
            incomplete_dir = Path(tmp) / "incomplete"
            incomplete_dir.mkdir()
            incomplete_paths, _ = write_study(incomplete_dir, self.trial, drop_private=True)
            incomplete = run_cli("score", str(incomplete_paths["roster"]), str(incomplete_paths["cases"]),
                                 str(incomplete_paths["labels"]), str(incomplete_paths["runs"]),
                                 "--freeze-file", str(incomplete_paths["freeze"]))
            self.assertEqual(json.loads(incomplete.stdout)["screen"], "incomplete")
            paired_path = Path(tmp) / "paired.jsonl"
            paired_path.write_text(jsonl(
                paired_row(id="p1", arm="visible"),
                paired_row(id="p1", arm="withheld"),
            ))
            self.assertEqual(run_cli("paired", str(paired_path)).returncode, 0)
            self.assertEqual(expected["screen"], "met")

    def test_uos_t08_declined_cases_and_changed_freeze_break_scoring(self):
        roster = self.trial.read_roster(io.StringIO(roster_text(
            roster_row(),
            roster_row(id="ticket-02", repo="repo-beta", base=REV_C, head=REV_D,
                       ticket="Include refunds in the sales total."),
        )))
        cases = self.trial.read_cases(io.StringIO(case_text(
            case_row(),
            case_row(id="ticket-02", status="cannot_author", seconds=11, pairs=[]),
        )), roster)
        self.assertEqual(cases[1]["status"], "cannot_author")
        self.assertEqual(sum(row["seconds"] for row in cases), 23)
        with tempfile.TemporaryDirectory() as tmp:
            paths, _ = write_study(tmp, self.trial)
            rows = [json.loads(line) for line in paths["cases"].read_text().splitlines()]
            rows[0]["pairs"][0]["expect"] = "changed-after-freeze"
            paths["cases"].write_text(jsonl(*rows))
            scored = run_cli("score", str(paths["roster"]), str(paths["cases"]), str(paths["labels"]),
                             str(paths["runs"]), "--freeze-file", str(paths["freeze"]))
            self.assertEqual(scored.returncode, 2)
            self.assertIn("stale_digest", scored.stderr)
            self.assertNotIn("Traceback", scored.stderr)


def reviewer_bundle(trial, rows):
    roster_rows, case_rows, label_rows = [], [], []
    for index, (label, *_arms) in enumerate(rows):
        ident = f"ticket-{index:02d}"
        roster_rows.append(roster_row(id=ident, base=hex40(2 * index + 1), head=hex40(2 * index + 2)))
        case_rows.append(case_row(id=ident))
        label_rows.append(label_row(id=ident, label=label, corroborated=label != "unknown"))
    roster = trial.read_roster(io.StringIO(jsonl(*roster_rows)))
    cases = trial.read_cases(io.StringIO(jsonl(*case_rows)), roster)
    labels = trial.read_labels(io.StringIO(jsonl(*label_rows)), roster)
    digest = trial.freeze(cases)
    runs = [
        run_row(id=f"ticket-{index:02d}", arm=arm, result=result, digest=digest)
        for index, (_label, *arms) in enumerate(rows)
        for arm, result in zip(("ci", "private", "review"), arms)
    ]
    return roster, cases, labels, trial.read_runs(io.StringIO(jsonl(*runs)), roster, digest), digest


class ReviewerValueTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.trial = load_pr_trial()

    def test_uos_a05_reviewer_summary_separates_unique_and_shared_catches(self):
        bundle = reviewer_bundle(self.trial, [
            ("defect", "pass", "pass", "flag"),
            ("defect", "pass", "flag", "pass"),
            ("defect", "pass", "flag", "flag"),
            ("defect", "pass", "pass", "pass"),
            ("clean", "pass", "pass", "flag"),
            ("defect", "pass", "flag", "unrun"),
            ("unknown", "pass", "pass", "flag"),
        ])
        costs = self.trial.read_review_costs(io.StringIO(jsonl(
            {"id": "ticket-00", "cost_micros": 1200, "seconds": 30},
            {"id": "ticket-01", "cost_micros": None, "seconds": 20},
        )), bundle[0])
        report = self.trial.reviewer(*bundle, costs=costs)
        self.assertEqual(report["adjudicated"], 6)
        self.assertEqual(report["unknown"], 1)
        self.assertEqual(report["compared"], 5)
        self.assertEqual(report["compared_defects"], 4)
        self.assertEqual(report["compared_controls"], 1)
        self.assertEqual(report["unreviewed"], 1)
        self.assertEqual(report["unique_catches"], {"ci": 0, "private": 1, "review": 1})
        self.assertEqual(report["overlapping_catches"], 1)
        self.assertEqual(report["shared_misses"], 1)
        self.assertEqual(report["additional_false_alarms"], 1)
        self.assertIsNone(report["review_cost_micros"])
        self.assertEqual(report["missing_cost"], 4)
        self.assertEqual(report["review_median_seconds"], 20)
        self.assertEqual(report["missing_time"], 3)

        overlap = reviewer_bundle(self.trial, [("defect", "pass", "flag", "flag")])
        priced = self.trial.read_review_costs(io.StringIO(jsonl(
            {"id": "ticket-00", "cost_micros": 900, "seconds": 5},
        )), overlap[0])
        tied = self.trial.reviewer(*overlap, costs=priced)
        self.assertEqual(tied["unique_catches"]["review"], 0)
        self.assertEqual(tied["review_cost_micros"], 900)
        self.assertIsNone(self.trial.reviewer(*overlap)["review_cost_micros"])

    def test_uos_a05_reviewer_cannot_override_or_enable_a_model(self):
        self.assertEqual(self.trial.combined_verdict("pass", "flag", "pass"), "flag")
        self.assertEqual(self.trial.combined_verdict("flag", "pass", "pass"), "flag")
        self.assertEqual(self.trial.combined_verdict("pass", "unrun", "pass"), "unrun")
        self.assertEqual(self.trial.combined_verdict("pass", "pass", "flag"), "flag")
        bundle = reviewer_bundle(self.trial, [("defect", "pass", "pass", "flag")] * 10)
        self.assertEqual(self.trial.reviewer(*bundle)["evidence"], "unspecified")
        report = self.trial.reviewer(*bundle, evidence="synthetic")
        self.assertEqual(report["unique_catches"]["review"], 10)
        self.assertFalse(report["enable_reviewer"])
        self.assertIsNone(report["decision"])
        self.assertEqual(report["evidence"], "synthetic")
        with self.assertRaises(self.trial.TrialError):
            self.trial.read_review_costs(io.StringIO(jsonl(
                {"id": "ticket-00", "cost_micros": -1, "seconds": 5},
            )), bundle[0])

    def test_uos_a05_cli_reports_reviewer_value_without_case_content(self):
        with tempfile.TemporaryDirectory() as tmp:
            paths, _ = write_study(tmp, self.trial)
            costs = Path(tmp) / "costs.jsonl"
            costs.write_text("")
            done = run_cli("reviewer", str(paths["roster"]), str(paths["cases"]), str(paths["labels"]),
                           str(paths["runs"]), "--freeze-file", str(paths["freeze"]), "--costs", str(costs))
            self.assertEqual(done.returncode, 0, done.stderr)
            report = json.loads(done.stdout)
            self.assertEqual(report["adjudicated"], 50)
            self.assertIsNone(report["review_cost_micros"])
            self.assertNotIn("50 -8", done.stdout)
            self.assertNotIn(tmp, done.stdout)
        self.assertIn("pr_trial.py reviewer", (ROOT / "docs" / "PR_TRIAL.md").read_text())
