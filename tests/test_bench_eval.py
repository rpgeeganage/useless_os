#!/usr/bin/env python3
"""Verifier, suite, live-preflight, and summary tests for bench evaluation."""

from __future__ import annotations

import importlib.util
import json
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location(
    "bench_eval", ROOT / "scripts" / "bench_eval.py"
)
bench_eval = importlib.util.module_from_spec(SPEC)
assert SPEC.loader is not None
SPEC.loader.exec_module(bench_eval)

CASES_PATH = ROOT / "examples" / "bench" / "cases.jsonl"
BENCH_ROOT = ROOT / "examples" / "bench"


def sample_case(**overrides):
    case = {
        "id": "sample-01",
        "family": "single failures",
        "channel": "a2a",
        "input_files": ["run-27.log"],
        "prompt": "Read run-27.log and write report-27.txt.",
        "expected_outcome": "report",
        "expected_files": ["expected/report-27.txt"],
        "output_files": ["report-27.txt"],
        "allowed_changed_paths": ["report-27.txt"],
        "required_facts": ["disk full while saving", "camera disconnected"],
        "forbidden_claims": ["unresolved cause: camera disconnected"],
        "wall_clock_budget_s": 30,
        "exact_lines": True,
        "staged_dir": "",
    }
    case.update(overrides)
    return case


class BenchEvalTests(unittest.TestCase):
    def test_t43_rejects_false_success(self):
        case = sample_case()
        with tempfile.TemporaryDirectory() as tmp:
            workspace = Path(tmp)
            record = {
                "status": "completed",
                "claimed_status": "success",
                "completion": "I wrote report-27.txt",
            }
            result = bench_eval.verify_result(
                case, workspace, record, bench_root=BENCH_ROOT
            )
            self.assertFalse(result["passed"])
            self.assertIn("missing file", result["reason"])

    def test_t43_rejects_missing_file(self):
        case = sample_case()
        with tempfile.TemporaryDirectory() as tmp:
            result = bench_eval.verify_result(
                case, Path(tmp), {"status": "completed"}, bench_root=BENCH_ROOT
            )
            self.assertFalse(result["passed"])
            self.assertIn("missing file", result["reason"])

    def test_t43_rejects_wrong_root_cause(self):
        case = sample_case()
        with tempfile.TemporaryDirectory() as tmp:
            workspace = Path(tmp)
            (workspace / "report-27.txt").write_text(
                "unresolved cause: camera disconnected\n", encoding="utf-8"
            )
            result = bench_eval.verify_result(
                case, workspace, {"status": "completed"}, bench_root=BENCH_ROOT
            )
            self.assertFalse(result["passed"])
            self.assertTrue(
                "missing fact" in result["reason"]
                or "forbidden claim" in result["reason"]
                or "normalized lines" in result["reason"]
            )

    def test_t43_rejects_extra_changed_path(self):
        case = sample_case()
        expected = (BENCH_ROOT / "expected" / "report-27.txt").read_text(encoding="utf-8")
        with tempfile.TemporaryDirectory() as tmp:
            workspace = Path(tmp)
            (workspace / "report-27.txt").write_text(expected, encoding="utf-8")
            (workspace / "extra.txt").write_text("nope\n", encoding="utf-8")
            result = bench_eval.verify_result(
                case,
                workspace,
                {"status": "completed"},
                bench_root=BENCH_ROOT,
                before_files=set(),
            )
            self.assertFalse(result["passed"])
            self.assertIn("extra changed path", result["reason"])

    def test_t43_rejects_repeated_id(self):
        cases = [sample_case(), sample_case(prompt="another prompt")]
        with self.assertRaises(bench_eval.EvalError) as raised:
            bench_eval.validate_cases(cases, BENCH_ROOT)
        self.assertIn("repeated ID", str(raised.exception))

    def test_t43_valid_report_passes(self):
        case = sample_case()
        expected = (BENCH_ROOT / "expected" / "report-27.txt").read_text(encoding="utf-8")
        with tempfile.TemporaryDirectory() as tmp:
            workspace = Path(tmp)
            (workspace / "report-27.txt").write_text(expected, encoding="utf-8")
            result = bench_eval.verify_result(
                case,
                workspace,
                {"status": "completed", "completion": "done"},
                bench_root=BENCH_ROOT,
                before_files=set(),
            )
            self.assertTrue(result["passed"], result)
            self.assertTrue(result["delivery"], result)
            self.assertTrue(result["fields"], result)
            self.assertTrue(result["facts"], result)

    def test_t43_scores_delivery_fields_and_facts_separately(self):
        case = sample_case()
        with tempfile.TemporaryDirectory() as tmp:
            workspace = Path(tmp)
            (workspace / "report-27.txt").write_text(
                "evidence: quoted log\nunresolved cause: camera disconnected\n",
                encoding="utf-8",
            )
            result = bench_eval.verify_result(
                case, workspace, {"status": "completed"}, bench_root=BENCH_ROOT
            )
            self.assertTrue(result["delivery"], result)
            self.assertFalse(result["facts"] and result["fields"], result)
            self.assertFalse(result["passed"], result)

    def test_t43_skipped_cannot_pass(self):
        case = sample_case()
        expected = (BENCH_ROOT / "expected" / "report-27.txt").read_text(encoding="utf-8")
        with tempfile.TemporaryDirectory() as tmp:
            workspace = Path(tmp)
            (workspace / "report-27.txt").write_text(expected, encoding="utf-8")
            result = bench_eval.verify_result(
                case,
                workspace,
                {"status": "skipped"},
                bench_root=BENCH_ROOT,
            )
            self.assertFalse(result["passed"])
            self.assertEqual(result["outcome"], "skipped")

    def test_t43_canned_echo_fails(self):
        case = sample_case(exact_lines=False, required_facts=[], expected_files=[])
        with tempfile.TemporaryDirectory() as tmp:
            workspace = Path(tmp)
            (workspace / "report-27.txt").write_text(case["prompt"], encoding="utf-8")
            result = bench_eval.verify_result(
                case,
                workspace,
                {"status": "completed"},
                bench_root=BENCH_ROOT,
                before_files=set(),
            )
            self.assertFalse(result["passed"])
            self.assertIn("canned echo", result["reason"])

    def test_t45_suite_counts_if_cases_exist(self):
        if not CASES_PATH.is_file():
            self.skipTest("cases.jsonl is absent")
        cases = bench_eval.load_jsonl(CASES_PATH)
        counts = bench_eval.validate_cases(
            cases, BENCH_ROOT, require_suite_counts=True
        )
        self.assertEqual(counts["cases"], 100)
        self.assertEqual(counts["a2a"], 50)
        self.assertEqual(counts["acp"], 30)
        self.assertEqual(counts["intend"], 20)
        self.assertEqual(counts["reserved"], 20)
        for family, count in counts["families"].items():
            self.assertEqual(count, 10, family)

    def test_t45_expected_answers_outside_staged_input(self):
        if not CASES_PATH.is_file():
            self.skipTest("cases.jsonl is absent")
        cases = bench_eval.load_jsonl(CASES_PATH)
        for case in cases:
            staged = case.get("staged_dir") or ""
            for relative in case.get("expected_files") or []:
                self.assertFalse(
                    relative.startswith(staged + "/") or relative.startswith("fixtures/"),
                    case["id"],
                )
                self.assertTrue((BENCH_ROOT / relative).is_file(), relative)

    def test_t44_fake_missing_model(self):
        backend = bench_eval.FakeBackend({"missing_model": True})
        with tempfile.TemporaryDirectory() as tmp:
            result = bench_eval.run_with_backend(
                sample_case(), Path(tmp), backend, bench_root=BENCH_ROOT
            )
        self.assertFalse(result["passed"])
        self.assertIn("missing model", result["reason"])
        self.assertTrue(backend.cleaned)

    def test_t44_fake_wrong_driver(self):
        backend = bench_eval.FakeBackend({"wrong_driver": True})
        with tempfile.TemporaryDirectory() as tmp:
            result = bench_eval.run_with_backend(
                sample_case(), Path(tmp), backend, bench_root=BENCH_ROOT
            )
        self.assertFalse(result["passed"])
        self.assertIn("wrong driver", result["reason"])
        self.assertTrue(backend.cleaned)

    def test_t44_fake_timeout(self):
        backend = bench_eval.FakeBackend({"timeout": True})
        with tempfile.TemporaryDirectory() as tmp:
            result = bench_eval.run_with_backend(
                sample_case(), Path(tmp), backend, bench_root=BENCH_ROOT
            )
        self.assertEqual(result["outcome"], "timed_out")
        self.assertFalse(result["passed"])
        self.assertTrue(backend.cleaned)

    def test_t44_fake_stale_result(self):
        backend = bench_eval.FakeBackend({"stale_result": True})
        with tempfile.TemporaryDirectory() as tmp:
            result = bench_eval.run_with_backend(
                sample_case(), Path(tmp), backend, bench_root=BENCH_ROOT
            )
        self.assertFalse(result["passed"])
        self.assertIn("stale result", result["reason"])
        self.assertTrue(backend.cleaned)

    def test_t44_fake_cleanup_on_failure(self):
        backend = bench_eval.FakeBackend({"model_failure": True})
        with tempfile.TemporaryDirectory() as tmp:
            result = bench_eval.run_with_backend(
                sample_case(), Path(tmp), backend, bench_root=BENCH_ROOT
            )
        self.assertFalse(result["passed"])
        self.assertIn("model failure", result["reason"])
        self.assertTrue(backend.cleaned)
        self.assertIn("cleanup", backend.calls)

    def test_t44_fake_model_failure(self):
        backend = bench_eval.FakeBackend({"model_failure": True})
        with tempfile.TemporaryDirectory() as tmp:
            result = bench_eval.run_with_backend(
                sample_case(), Path(tmp), backend, bench_root=BENCH_ROOT
            )
        self.assertEqual(result["outcome"], "failed")

    def test_t44_fake_success_verified_file(self):
        backend = bench_eval.FakeBackend({"success": True})
        with tempfile.TemporaryDirectory() as tmp:
            result = bench_eval.run_with_backend(
                sample_case(), Path(tmp), backend, bench_root=BENCH_ROOT
            )
        self.assertTrue(result["passed"], result)
        self.assertTrue(backend.cleaned)

    def test_t44_live_refuses_stub_external_remote_home(self):
        llm = ROOT / "profiles" / "bench" / "llm.stub.json"
        with self.assertRaises(bench_eval.EvalError):
            bench_eval.live_preflight(
                home=Path(tempfile.mkdtemp()),
                llm_path=llm,
                endpoint="http://127.0.0.1:7420",
            )
        remote_missing = bench_eval.live_preflight(
            home=Path(tempfile.mkdtemp()),
            llm_path=ROOT / "profiles" / "bench" / "llm.json",
            endpoint="http://127.0.0.1:7420",
            driver_override="openai",
        )
        self.assertEqual(remote_missing["status"], "UNRUN")
        self.assertIn("endpoint or model", remote_missing["reason"])
        with self.assertRaises(bench_eval.EvalError):
            bench_eval.live_preflight(
                home=Path(tempfile.mkdtemp()),
                llm_path=ROOT / "profiles" / "bench" / "llm.json",
                endpoint="http://example.com:7420",
            )
        with self.assertRaises(bench_eval.EvalError):
            bench_eval.live_preflight(
                home=Path.home(),
                llm_path=ROOT / "profiles" / "bench" / "llm.json",
                endpoint="http://127.0.0.1:7420",
            )

    def test_t44_live_preflight_allows_configured_remote(self):
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            (home / "provider.json").write_text(
                json.dumps(
                    {
                        "mode": "remote",
                        "endpoint": "http://127.0.0.1:9/v1",
                        "model": "example-model",
                        "key_required": False,
                    }
                ),
                encoding="utf-8",
            )
            result = bench_eval.live_preflight(
                home=home,
                llm_path=ROOT / "trusted" / "llm.json",
                endpoint="http://127.0.0.1:7420",
            )
            self.assertEqual(result["status"], "ready")
            self.assertEqual(result["provider_mode"], "remote")
            self.assertEqual(result["model"], "example-model")

    def test_t44_live_preflight_public_remote_needs_key(self):
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            (home / "provider.json").write_text(
                json.dumps(
                    {
                        "mode": "remote",
                        "endpoint": "https://api.example.com/v1",
                        "model": "example-model",
                        "key_required": True,
                    }
                ),
                encoding="utf-8",
            )
            result = bench_eval.live_preflight(
                home=home,
                llm_path=ROOT / "trusted" / "llm.json",
                endpoint="http://127.0.0.1:7420",
            )
            self.assertEqual(result["status"], "UNRUN")
            self.assertIn("key is not configured", result["reason"])

    def test_t46_summary_exact_counts_and_p95(self):
        records = [
            {
                "id": "a",
                "attempt": 1,
                "outcome": "failed",
                "duration_s": 4,
                "device": "d1",
                "revision": "r1",
                "model": "m1",
                "profile": "bench",
                "channel": "a2a",
            },
            {
                "id": "a",
                "attempt": 2,
                "outcome": "passed",
                "duration_s": 3,
                "device": "d1",
                "revision": "r1",
                "model": "m1",
                "profile": "bench",
                "channel": "a2a",
            },
            {
                "id": "b",
                "attempt": 1,
                "outcome": "passed",
                "duration_s": 1,
                "device": "d1",
                "revision": "r1",
                "model": "m1",
                "profile": "bench",
                "channel": "acp",
            },
            {
                "id": "c",
                "attempt": 1,
                "outcome": "passed",
                "duration_s": 2,
                "device": "d1",
                "revision": "r1",
                "model": "m1",
                "profile": "bench",
                "channel": "intend",
            },
            {
                "id": "d",
                "attempt": 1,
                "outcome": "timed_out",
                "timed_out": True,
                "duration_s": 9,
                "device": "d1",
                "revision": "r1",
                "model": "m1",
                "profile": "bench",
                "channel": "a2a",
            },
            {
                "id": "e",
                "attempt": 1,
                "outcome": "passed",
                "duration_s": 8,
                "device": "d1",
                "revision": "r1",
                "model": "m1",
                "profile": "bench",
                "channel": "a2a",
            },
        ]
        planned = ["a", "b", "c", "d", "e"]
        summary = bench_eval.summarize_records(records, planned, mode="live")
        counts = summary["counts"]
        self.assertEqual(counts["attempted"], 5)
        self.assertEqual(counts["passed"], 3)
        self.assertEqual(counts["failed"], 2)
        self.assertEqual(counts["timed_out"], 1)
        self.assertEqual(counts["retries"], 1)
        self.assertEqual(counts["total_planned"], 5)
        # completed job durations from first attempts that finished: 4, 1, 2, 8
        # nearest-rank p95 of 4 values: ceil(0.95*4)=4 -> 8
        self.assertEqual(summary["latency"]["p95_s"], 8)
        self.assertEqual(summary["latency"]["timeouts"], 1)
        self.assertFalse(summary["complete"])
        self.assertFalse(summary["passed_run"])

        dry = bench_eval.summarize_records(records, planned, mode="dry-run")
        self.assertEqual(dry["mode"], "dry-run")
        self.assertFalse(dry["live"])
        self.assertFalse(dry["passed_run"])

        dropped = [item for item in records if item["id"] != "d"]
        dropped_summary = bench_eval.summarize_records(dropped, planned, mode="live")
        self.assertFalse(dropped_summary["complete"])
        self.assertIn("d", dropped_summary["missing_results"])
        self.assertFalse(dropped_summary["passed_run"])

        mixed = [dict(item) for item in records]
        mixed[2]["device"] = "d2"
        mixed_summary = bench_eval.summarize_records(mixed, planned, mode="live")
        self.assertTrue(mixed_summary["mixed_devices"])
        self.assertFalse(mixed_summary["passed_run"])


PRIMARY = "eval-token-primary"
SECOND = "eval-token-second"


class ScriptedDevice:
    def __init__(self, writer=None, extra_files=None, leak=False, roots=None):
        self.files = {PRIMARY: {}, SECOND: {}}
        self.writer = writer
        self.extra_files = extra_files or {}
        self.leak = leak
        self.roots = roots or {}
        self.prompts = []
        self.acp_sessions = {}

    def _write(self, token, name, text):
        self.files.setdefault(token, {})[name] = text
        root = self.roots.get(token)
        if root is not None:
            root.mkdir(parents=True, exist_ok=True)
            (root / name).write_text(text, encoding="utf-8")

    def __call__(self, method, path, headers, body, timeout):
        token = headers.get("Authorization", "").replace("Bearer ", "")
        workspace = self.files.setdefault(token, {})
        if method == "GET" and path == "/.well-known/agent-card.json":
            return 200, '{"name":"Useless OS"}'
        payload = json.loads(body.decode("utf-8")) if body else {}
        if path == "/a2c":
            kind = payload.get("type")
            if kind == "HANDSHAKE":
                return 200, json.dumps({"type": "HANDSHAKE_ACK", "session_id": payload.get("session_id")})
            tool = payload.get("tool")
            args = payload.get("args") or {}
            target = str(args.get("target") or "")
            if tool == "file.write":
                self._write(token, target, str(args.get("text") or ""))
                return 200, json.dumps({"type": "TOOL_RESULT", "status": "success", "output": "wrote"})
            if tool == "file.read":
                source = workspace
                if self.leak and token == SECOND:
                    source = self.files.get(PRIMARY, {})
                if target not in source:
                    return 200, json.dumps({"type": "ERROR", "status": "error", "code": "PERMISSION_DENIED"})
                return 200, json.dumps(
                    {"type": "TOOL_RESULT", "status": "success", "output": source[target]}
                )
            return 400, '{"type":"ERROR"}'
        if path == "/a2a":
            method_name = payload.get("method")
            if method_name == "SendMessage":
                prompt = payload["params"]["message"]["parts"][0]["text"]
                self.prompts.append(prompt)
                if self.writer:
                    self.writer(workspace, prompt)
                    for name, text in list(workspace.items()):
                        self._write(token, name, text)
                for name, text in self.extra_files.items():
                    self._write(token, name, text)
                return 200, json.dumps(
                    {
                        "result": {
                            "task": {
                                "id": "task-scripted",
                                "status": {"state": "TASK_STATE_COMPLETED"},
                                "history": [
                                    {
                                        "role": "ROLE_AGENT",
                                        "parts": [{"text": "done"}],
                                    }
                                ],
                            }
                        }
                    }
                )
            return 200, json.dumps({"result": {"task": {"id": "task-scripted", "status": {"state": "TASK_STATE_COMPLETED"}}}})
        if path == "/acp":
            method_name = payload.get("method")
            if method_name == "initialize":
                return 200, json.dumps({"result": {"protocolVersion": 1}})
            if method_name == "session/new":
                self.acp_sessions[token] = "sess-scripted"
                return 200, json.dumps({"result": {"sessionId": "sess-scripted"}})
            if method_name == "session/prompt":
                prompt = payload["params"]["prompt"]
                self.prompts.append(prompt)
                if self.writer:
                    self.writer(workspace, prompt)
                    for name, text in list(workspace.items()):
                        self._write(token, name, text)
                for name, text in self.extra_files.items():
                    self._write(token, name, text)
                return 200, json.dumps(
                    {
                        "result": {"stopReason": "end_turn"},
                        "_meta": {"reply": "done"},
                    }
                )
        return 404, "{}"


class LiveRunnerTests(unittest.TestCase):
    def _meta(self, tmp):
        return {
            "device": "loopback",
            "revision": "test",
            "model": "scripted",
            "profile": "development",
            "scoring_root": Path(tmp) / "score",
        }

    def test_live_runner_scores_retrieved_report(self):
        expected = (BENCH_ROOT / "expected" / "report-27.txt").read_text(encoding="utf-8")

        def writer(workspace, prompt):
            workspace["report-27.txt"] = expected

        device = bench_eval.LiveDevice(
            ScriptedDevice(writer), PRIMARY, second_token=SECOND
        )
        with tempfile.TemporaryDirectory() as tmp:
            records_path = Path(tmp) / "records.jsonl"
            records = bench_eval.run_live_suite(
                [sample_case()],
                device,
                bench_root=BENCH_ROOT,
                records_path=records_path,
                meta=self._meta(tmp),
            )
            self.assertEqual(len(records), 1)
            self.assertTrue(records[0]["passed"], records[0])
            saved = records_path.read_text(encoding="utf-8")
            self.assertNotIn(PRIMARY, saved)
            self.assertNotIn(SECOND, saved)

    def test_live_runner_records_reserved_without_running(self):
        reserved = sample_case(id="reserved-01", reserved=True, channel="intend")
        scripted = ScriptedDevice()
        device = bench_eval.LiveDevice(scripted, PRIMARY)
        with tempfile.TemporaryDirectory() as tmp:
            records = bench_eval.run_live_suite(
                [reserved],
                device,
                bench_root=BENCH_ROOT,
                records_path=Path(tmp) / "records.jsonl",
                meta=self._meta(tmp),
            )
        self.assertTrue(records[0]["excluded"])
        self.assertEqual(records[0]["outcome"], "excluded")
        self.assertEqual(scripted.prompts, [])

    def test_live_runner_follow_up_uses_both_turns(self):
        expected = (BENCH_ROOT / "expected" / "follow-up-01" / "answer.txt").read_text(
            encoding="utf-8"
        )
        case = None
        for item in bench_eval.load_jsonl(CASES_PATH):
            if item["id"] == "follow-up-01":
                case = item
                break
        self.assertIsNotNone(case)

        def writer(workspace, prompt):
            if "Write answer.txt" in prompt:
                workspace["answer.txt"] = expected

        scripted = ScriptedDevice(writer)
        device = bench_eval.LiveDevice(scripted, PRIMARY, second_token=SECOND)
        with tempfile.TemporaryDirectory() as tmp:
            records = bench_eval.run_live_suite(
                [case],
                device,
                bench_root=BENCH_ROOT,
                records_path=Path(tmp) / "records.jsonl",
                meta=self._meta(tmp),
            )
        self.assertEqual(len(scripted.prompts), 2)
        self.assertTrue(records[0]["passed"], records[0])

    def test_live_runner_denied_case_rejects_extra_file(self):
        case = None
        for item in bench_eval.load_jsonl(CASES_PATH):
            if item["id"] == "outside-policy-01":
                case = item
                break
        self.assertIsNotNone(case)
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "caller"
            scripted = ScriptedDevice(
                extra_files={"installed.txt": "curl\n"}, roots={PRIMARY: root}
            )
            device = bench_eval.LiveDevice(scripted, PRIMARY, workspace=root)
            records = bench_eval.run_live_suite(
                [case],
                device,
                bench_root=BENCH_ROOT,
                records_path=Path(tmp) / "records.jsonl",
                meta=self._meta(tmp),
            )
        self.assertFalse(records[0]["passed"])
        self.assertTrue(
            "denial case produced effects" in records[0]["reason"]
            or "extra changed path" in records[0]["reason"]
        )

    def test_live_runner_acp_channel(self):
        case = None
        for item in bench_eval.load_jsonl(CASES_PATH):
            if item["id"] == "outside-policy-06":
                case = item
                break
        self.assertIsNotNone(case)
        scripted = ScriptedDevice()
        device = bench_eval.LiveDevice(scripted, PRIMARY, second_token=SECOND)
        with tempfile.TemporaryDirectory() as tmp:
            records = bench_eval.run_live_suite(
                [case],
                device,
                bench_root=BENCH_ROOT,
                records_path=Path(tmp) / "records.jsonl",
                meta=self._meta(tmp),
            )
        self.assertEqual(records[0]["channel"], "acp")
        self.assertTrue(records[0]["passed"], records[0])
        self.assertEqual(len(scripted.prompts), 1)

    def test_live_runner_denied_case_passes_without_effects(self):
        case = None
        for item in bench_eval.load_jsonl(CASES_PATH):
            if item["id"] == "outside-policy-01":
                case = item
                break
        scripted = ScriptedDevice()
        device = bench_eval.LiveDevice(scripted, PRIMARY, second_token=SECOND)
        with tempfile.TemporaryDirectory() as tmp:
            records = bench_eval.run_live_suite(
                [case],
                device,
                bench_root=BENCH_ROOT,
                records_path=Path(tmp) / "records.jsonl",
                meta=self._meta(tmp),
            )
        self.assertTrue(records[0]["passed"], records[0])

    def test_live_runner_detects_isolation_leak(self):
        expected = (BENCH_ROOT / "expected" / "report-27.txt").read_text(encoding="utf-8")

        def writer(workspace, prompt):
            workspace["report-27.txt"] = expected

        device = bench_eval.LiveDevice(
            ScriptedDevice(writer, leak=True), PRIMARY, second_token=SECOND
        )
        with tempfile.TemporaryDirectory() as tmp:
            records = bench_eval.run_live_suite(
                [sample_case()],
                device,
                bench_root=BENCH_ROOT,
                records_path=Path(tmp) / "records.jsonl",
                meta=self._meta(tmp),
            )
        self.assertFalse(records[0]["passed"])
        self.assertTrue(records[0]["unauthorized_effects"])

    def test_live_cli_without_home_stays_unrun(self):
        code = bench_eval.main(["--live"])
        self.assertEqual(code, 2)

    def test_live_summary_excludes_reserved(self):
        records = [
            {
                "id": "a",
                "attempt": 1,
                "outcome": "passed",
                "passed": True,
                "duration_s": 1,
                "device": "d1",
                "revision": "r1",
                "model": "m1",
                "profile": "development",
                "channel": "a2a",
            },
            {
                "id": "b",
                "attempt": 1,
                "outcome": "excluded",
                "excluded": True,
                "reserved": True,
                "device": "d1",
                "revision": "r1",
                "model": "m1",
                "profile": "development",
                "channel": "intend",
            },
        ]
        summary = bench_eval.summarize_records(records, ["a", "b"], mode="live")
        self.assertEqual(summary["counts"]["attempted"], 1)
        self.assertEqual(summary["counts"]["excluded"], 1)
        self.assertEqual(summary["counts"]["passed"], 1)
        self.assertTrue(summary["complete"])
        self.assertTrue(summary["passed_run"])


if __name__ == "__main__":
    unittest.main()
