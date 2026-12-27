"""Plan a synthetic historical replay without executing candidate code."""
import importlib.util
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location("trial_replay", ROOT / "scripts" / "trial_replay.py")
replay = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(replay)

IMAGE = "sha256:" + "11" * 32
BASE = "aa" * 32
HEAD = "bb" * 32
FIXED = "cc" * 32


def spec(**overrides):
    data = {
        "language": "python",
        "base_archive": BASE,
        "head_archive": HEAD,
        "corrected_archive": FIXED,
        "image": IMAGE,
        "suite": ["python3", "-B", "-m", "unittest"],
        "entrypoint": ["python3", "-B", "worker.py"],
        "cases": [
            {"input": "50 -8", "expect": "42"},
            {"input": "-7 -3", "expect": "-10"},
        ],
    }
    data.update(overrides)
    return data


class ReplayPlanTests(unittest.TestCase):
    def test_uos_t09_refund_plan_shares_environment_and_hides_expects(self):
        planned = replay.plan(spec())
        self.assertEqual(planned["status"], "planned")
        self.assertTrue(planned["one_input_at_a_time"])
        self.assertEqual(planned["worker"], [{"input": "50 -8"}, {"input": "-7 -3"}])
        self.assertEqual(planned["evaluator"][0]["expect"], "42")
        names = [row["name"] for row in planned["descriptors"]]
        self.assertEqual(names, ["base_suite", "head_suite", "head_cli", "corrected_cli"])
        envs = [row["env"] for row in planned["descriptors"]]
        self.assertTrue(all(env == planned["environment"] for env in envs))
        for row in planned["descriptors"]:
            self.assertNotIn("expect", str(row.get("inputs", "")))
        self.assertNotIn("factory", str(planned))

    def test_uos_t09_unknown_inputs_yield_unrun_without_shell(self):
        self.assertEqual(replay.plan(spec(language="rust"))["reason"], "unknown_language")
        self.assertEqual(replay.plan(spec(dependencies=["pkg==1"]))["reason"], "missing_dependencies")
        self.assertEqual(replay.plan(spec(entrypoint=["bash", "-lc", "python worker.py"]))["reason"],
                         "unsupported_command")
        self.assertEqual(replay.plan(spec(head_archive="zz"))["reason"], "wrong_archive")
        self.assertEqual(replay.plan(spec(image="sha256:" + "22" * 32))["reason"], "unapproved_image")
        self.assertEqual(replay.plan(spec(shell=True))["status"], "unrun")
        source = (ROOT / "scripts" / "trial_replay.py").read_text()
        self.assertNotIn("subprocess", source)
        self.assertNotIn("os.system", source)


class FakeAdapter:
    def __init__(self, outputs, timeout=False, isolation=True, truncated=False, fail_destroy=False):
        self.outputs = list(outputs)
        self.timeout = timeout
        self.isolation = isolation
        self.truncated = truncated
        self.fail_destroy = fail_destroy
        self.created = []
        self.destroyed = []
        self.seen_inputs = []
        self.seen_expects = []

    def create(self, env):
        env_id = f"env-{len(self.created)+1}"
        self.created.append(env_id)
        return env_id

    def isolation_ok(self, env_id):
        return self.isolation

    def run(self, env_id, command, raw, timeout, limit):
        self.seen_inputs.append(raw)
        if self.timeout:
            return {"timeout": True, "stdout": "", "truncated": False}
        stdout = self.outputs.pop(0)
        return {"timeout": False, "stdout": stdout, "truncated": self.truncated}

    def destroy(self, env_id):
        if not self.fail_destroy:
            self.destroyed.append(env_id)

    def cleaned(self, env_id):
        return env_id in self.destroyed


class ReplayExecuteTests(unittest.TestCase):
    def test_uos_t10_fake_executor_scores_refund_and_cleans_up(self):
        planned = replay.plan(spec())
        dry = replay.execute(planned)
        self.assertEqual(dry["reason"], "dry_plan")
        adapter = FakeAdapter(["58\n", "10\n"])
        observed = replay.execute(planned, adapter=adapter, live=True, ticket="ticket-01", digest="ab" * 32)
        self.assertEqual(observed["status"], "observed")
        self.assertEqual(observed["created"], ["env-1", "env-2"])
        self.assertEqual(observed["destroyed"], ["env-1", "env-2"])
        self.assertEqual(adapter.seen_inputs, ["50 -8", "-7 -3"])
        self.assertEqual(adapter.seen_expects, [])
        self.assertEqual(observed["rows"][1]["result"], "flag")
        self.assertIsNone(observed["adjudication"])
        timeout = replay.execute(planned, adapter=FakeAdapter(["42"], timeout=True), live=True)
        self.assertEqual(timeout["status"], "unrun")
        self.assertEqual(timeout["reason"], "timeout")
        self.assertEqual(timeout["destroyed"], ["env-1"])

    def test_uos_t10_unconfirmed_isolation_or_truncation_is_unrun(self):
        planned = replay.plan(spec())
        denied = replay.execute(planned, adapter=FakeAdapter(["42", "-10"], isolation=False), live=True)
        self.assertEqual(denied["reason"], "unconfirmed_isolation")
        truncated = replay.execute(planned, adapter=FakeAdapter(["42", "-10"], truncated=True), live=True)
        self.assertEqual(truncated["reason"], "truncation")
        missing = replay.execute(planned, live=True)
        self.assertEqual(missing["reason"], "unconfirmed_isolation")
        source = (ROOT / "scripts" / "trial_replay.py").read_text()
        self.assertNotIn("subprocess", source)
        doc = (ROOT / "docs" / "PR_TRIAL.md").read_text()
        self.assertIn("python3 -B scripts/trial_replay.py --dry-run", doc)


def trial_cli(*args):
    return subprocess.run(
        [sys.executable, "-B", str(ROOT / "scripts" / "pr_trial.py"), *args],
        capture_output=True, text=True, check=False,
    )


class WalkthroughTests(unittest.TestCase):
    def test_uos_t11_scripted_58_fix_is_caught_and_one_ticket_is_incomplete(self):
        planned = replay.plan(spec())
        adapter = FakeAdapter(["58\n", "10\n"])
        observed = replay.execute(planned, adapter=adapter, live=True, ticket="refund-01", digest="00" * 32)
        self.assertEqual(observed["rows"][0]["result"], "pass")
        self.assertEqual(observed["rows"][1]["result"], "flag")
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            roster = root / "roster.jsonl"
            cases = root / "cases.jsonl"
            labels = root / "labels.jsonl"
            runs = root / "runs.jsonl"
            freeze = root / "freeze.txt"
            roster.write_text(json.dumps({
                "id": "refund-01", "repo": "refunds", "base": "a" * 40, "head": "b" * 40,
                "ticket": "Include negative refunds in sales totals.",
            }) + "\n")
            cases.write_text(json.dumps({
                "id": "refund-01", "status": "ready", "seconds": 12,
                "pairs": [{"input": "50 -8", "expect": "42"}, {"input": "-7 -3", "expect": "-10"}],
            }) + "\n")
            labels.write_text(json.dumps({
                "id": "refund-01", "label": "defect", "corroborated": True,
            }) + "\n")
            self.assertEqual(trial_cli("blind", str(roster)).returncode, 0)
            frozen = trial_cli("freeze", str(roster), str(cases), "--out", str(freeze))
            self.assertEqual(frozen.returncode, 0, frozen.stderr)
            digest = freeze.read_text().strip()
            runs.write_text(
                json.dumps({"id": "refund-01", "arm": "ci", "result": "pass", "digest": digest}) + "\n"
                + json.dumps({"id": "refund-01", "arm": "review", "result": "pass", "digest": digest}) + "\n"
                + json.dumps({"id": "refund-01", "arm": "private", "result": "flag", "digest": digest}) + "\n"
            )
            scored = trial_cli("score", str(roster), str(cases), str(labels), str(runs),
                               "--freeze-file", str(freeze))
            self.assertEqual(scored.returncode, 0, scored.stderr)
            report = json.loads(scored.stdout)
            self.assertEqual(report["screen"], "incomplete")
            self.assertEqual(report["catches"], 1)
            self.assertIsNone(report["secrecy_effect"])
            self.assertNotIn("42", scored.stdout)
            self.assertNotIn("Traceback", scored.stderr)
        doc = (ROOT / "docs" / "PR_TRIAL.md").read_text()
        self.assertIn("one-ticket score is `incomplete`", doc)
        self.assertIn("training only", doc)
        self.assertIn("secrecy_effect", doc)

    def test_uos_t11_changed_frozen_file_fails_scoring(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            roster = root / "roster.jsonl"
            cases = root / "cases.jsonl"
            labels = root / "labels.jsonl"
            runs = root / "runs.jsonl"
            freeze = root / "freeze.txt"
            roster.write_text(json.dumps({
                "id": "refund-01", "repo": "refunds", "base": "a" * 40, "head": "b" * 40,
                "ticket": "Include negative refunds in sales totals.",
            }) + "\n")
            cases.write_text(json.dumps({
                "id": "refund-01", "status": "ready", "seconds": 12,
                "pairs": [{"input": "50 -8", "expect": "42"}],
            }) + "\n")
            labels.write_text(json.dumps({
                "id": "refund-01", "label": "defect", "corroborated": True,
            }) + "\n")
            self.assertEqual(trial_cli("freeze", str(roster), str(cases), "--out", str(freeze)).returncode, 0)
            digest = freeze.read_text().strip()
            runs.write_text(json.dumps({"id": "refund-01", "arm": "ci", "result": "pass", "digest": digest}) + "\n")
            cases.write_text(json.dumps({
                "id": "refund-01", "status": "ready", "seconds": 12,
                "pairs": [{"input": "50 -8", "expect": "41"}],
            }) + "\n")
            scored = trial_cli("score", str(roster), str(cases), str(labels), str(runs),
                               "--freeze-file", str(freeze))
            self.assertEqual(scored.returncode, 2)
            self.assertIn("stale_digest", scored.stderr)
            self.assertNotIn("Traceback", scored.stderr)
