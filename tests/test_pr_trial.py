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
