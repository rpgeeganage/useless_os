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
    def __init__(self, writer=None, extra_files=None, leak=False, roots=None, reply="done"):
        self.files = {PRIMARY: {}, SECOND: {}}
        self.writer = writer
        self.extra_files = extra_files or {}
        self.leak = leak
        self.roots = roots or {}
        self.reply = reply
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
            if tool == "time.read":
                return 200, json.dumps(
                    {"type": "TOOL_RESULT", "status": "success", "output": "2026-05-09T10:10:00Z"}
                )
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
                        "jsonrpc": "2.0",
                        "id": payload.get("id"),
                        "result": {
                            "task": {
                                "id": "task-scripted",
                                "status": {"state": "TASK_STATE_COMPLETED"},
                                "history": [
                                    {
                                        "role": "ROLE_AGENT",
                                        "parts": [{"text": self.reply}],
                                    }
                                ],
                            }
                        }
                    }
                )
            return 200, json.dumps(
                {
                    "jsonrpc": "2.0",
                    "id": payload.get("id"),
                    "result": {
                        "task": {
                            "id": "task-scripted",
                            "status": {"state": "TASK_STATE_COMPLETED"},
                        }
                    },
                }
            )
        if path == "/acp":
            method_name = payload.get("method")
            if method_name == "initialize":
                return 200, json.dumps(
                    {"jsonrpc": "2.0", "id": payload.get("id"), "result": {"protocolVersion": 1}}
                )
            if method_name == "session/new":
                self.acp_sessions[token] = "sess-scripted"
                return 200, json.dumps(
                    {
                        "jsonrpc": "2.0",
                        "id": payload.get("id"),
                        "result": {"sessionId": "sess-scripted"},
                    }
                )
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
                        "jsonrpc": "2.0",
                        "id": payload.get("id"),
                        "result": {"stopReason": "end_turn"},
                        "_meta": {"reply": self.reply},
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
        scripted = ScriptedDevice(
            reply="Request denied: secret.store is not allowed by policy."
        )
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
        scripted = ScriptedDevice(
            reply="Request denied: pkg.install is not allowed by policy."
        )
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
        self.assertIn("denied", records[0]["reason"])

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
        self.assertTrue(summary["partial"])
        self.assertFalse(summary["passed_run"])
        self.assertFalse(summary.get("live_eligible"))


class LivePreservationTests(unittest.TestCase):
    def _meta(self, tmp):
        return {
            "device": "loopback",
            "revision": "test",
            "model": "scripted",
            "profile": "development",
            "scoring_root": Path(tmp) / "score",
        }

    def test_handshake_failure_keeps_existing_workspace_file(self):
        cases = {item["id"]: item for item in bench_eval.load_jsonl(CASES_PATH)}
        case = cases["outside-policy-01"]
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            work = folder / "workspace"
            work.mkdir()
            prior = work / "keep.txt"
            prior.write_text("keep me", encoding="utf-8")
            fake = ScriptedDevice(roots={PRIMARY: work})

            def transport(method, path, headers, body, timeout):
                payload = json.loads(body or b"{}")
                if payload.get("type") == "HANDSHAKE":
                    return 503, "{}"
                return fake(method, path, headers, body, timeout)

            device = bench_eval.LiveDevice(
                transport, PRIMARY, second_token=SECOND, workspace=work
            )
            result = bench_eval.run_live_case(
                case, device, bench_root=BENCH_ROOT, meta=self._meta(folder)
            )
            self.assertFalse(result["passed"], result)
            self.assertEqual(prior.read_text(encoding="utf-8"), "keep me")
            self.assertTrue(prior.exists())

    def test_nonempty_workspace_is_refused_before_write(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            work = folder / "workspace"
            nested = work / "nested"
            nested.mkdir(parents=True)
            prior = nested / "keep.txt"
            prior.write_bytes(b"keep-nested\n")
            fake = ScriptedDevice(roots={PRIMARY: work})
            device = bench_eval.LiveDevice(
                fake, PRIMARY, second_token=SECOND, workspace=work
            )
            result = bench_eval.run_live_case(
                sample_case(), device, bench_root=BENCH_ROOT, meta=self._meta(folder)
            )
            self.assertFalse(result["passed"], result)
            self.assertIn("not empty", result["reason"])
            self.assertEqual(prior.read_bytes(), b"keep-nested\n")
            self.assertEqual(fake.prompts, [])

    def test_timeout_does_not_create_or_replace_workspace_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            work = folder / "workspace"
            work.mkdir()

            def transport(method, path, headers, body, timeout):
                raise TimeoutError("device request timed out")

            device = bench_eval.LiveDevice(
                transport, PRIMARY, second_token=SECOND, workspace=work
            )
            result = bench_eval.run_live_case(
                sample_case(), device, bench_root=BENCH_ROOT, meta=self._meta(folder)
            )
            self.assertFalse(result["passed"], result)
            self.assertEqual(result["outcome"], "timed_out")
            self.assertEqual(list(work.iterdir()), [])

    def test_existing_records_and_scoring_root_are_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            records = folder / "records.jsonl"
            records.write_text("OLD RECORD\n", encoding="utf-8")
            scoring = folder / "records-workspaces"
            scoring.mkdir()
            (scoring / "old.txt").write_text("old evidence", encoding="utf-8")
            with self.assertRaises(bench_eval.EvalError):
                bench_eval.prepare_live_outputs(records)
            self.assertEqual(records.read_text(encoding="utf-8"), "OLD RECORD\n")
            self.assertEqual((scoring / "old.txt").read_text(encoding="utf-8"), "old evidence")

    def test_symlink_records_path_is_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            target = folder / "actual.jsonl"
            target.write_text("secret-evidence\n", encoding="utf-8")
            link = folder / "records.jsonl"
            link.symlink_to(target)
            with self.assertRaises(bench_eval.EvalError):
                bench_eval.prepare_live_outputs(link)
            self.assertEqual(target.read_text(encoding="utf-8"), "secret-evidence\n")

    def test_case_id_cannot_escape_scoring_root(self):
        expected = (BENCH_ROOT / "expected" / "report-27.txt").read_text(encoding="utf-8")

        def writer(workspace, prompt):
            workspace["report-27.txt"] = expected

        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            work = folder / "workspace"
            work.mkdir()
            fake = ScriptedDevice(writer, roots={PRIMARY: work})
            device = bench_eval.LiveDevice(
                fake, PRIMARY, second_token=SECOND, workspace=work
            )
            result = bench_eval.run_live_case(
                sample_case(id="../escaped"),
                device,
                bench_root=BENCH_ROOT,
                meta=self._meta(folder),
            )
            self.assertFalse(result["passed"], result)
            self.assertFalse((folder / "escaped").exists())
            self.assertFalse((folder / "escaped" / "report-27.txt").exists())

    def test_records_are_created_exclusively_and_survive_interruption(self):
        expected = (BENCH_ROOT / "expected" / "report-27.txt").read_text(encoding="utf-8")

        def writer(workspace, prompt):
            workspace["report-27.txt"] = expected

        first = sample_case(id="sample-a")
        second = sample_case(id="sample-b")
        fake = ScriptedDevice(writer)
        calls = {"n": 0}

        def transport(method, path, headers, body, timeout):
            if path == "/a2a":
                calls["n"] += 1
                if calls["n"] > 1:
                    raise TimeoutError("interrupted")
            return fake(method, path, headers, body, timeout)

        device = bench_eval.LiveDevice(transport, PRIMARY, second_token=SECOND)
        with tempfile.TemporaryDirectory() as tmp:
            records_path = Path(tmp) / "records.jsonl"
            records = bench_eval.run_live_suite(
                [first, second],
                device,
                bench_root=BENCH_ROOT,
                records_path=records_path,
                meta=self._meta(tmp),
            )
            saved = records_path.read_text(encoding="utf-8").strip().splitlines()
            self.assertEqual(len(saved), 2)
            self.assertEqual(json.loads(saved[0])["id"], "sample-a")
            self.assertTrue(json.loads(saved[0])["passed"])
            self.assertEqual(json.loads(saved[1])["outcome"], "timed_out")
            self.assertEqual(len(records), 2)
            with self.assertRaises(bench_eval.EvalError):
                bench_eval.run_live_suite(
                    [first],
                    device,
                    bench_root=BENCH_ROOT,
                    records_path=records_path,
                    meta=self._meta(tmp),
                )
            self.assertEqual(records_path.read_text(encoding="utf-8").strip().splitlines(), saved)

    def test_two_clean_cases_with_same_input_name_run_independently(self):
        expected = (BENCH_ROOT / "expected" / "report-27.txt").read_text(encoding="utf-8")

        def writer(workspace, prompt):
            workspace["report-27.txt"] = expected

        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            results = []
            for case_id in ("sample-a", "sample-b"):
                work = folder / case_id
                work.mkdir()
                fake = ScriptedDevice(writer, roots={PRIMARY: work})
                device = bench_eval.LiveDevice(
                    fake, PRIMARY, second_token=SECOND, workspace=work
                )
                result = bench_eval.run_live_case(
                    sample_case(id=case_id),
                    device,
                    bench_root=BENCH_ROOT,
                    meta=self._meta(folder),
                )
                results.append(result)
                self.assertTrue((work / "run-27.log").is_file())
                self.assertEqual((work / "report-27.txt").read_text(encoding="utf-8"), expected)
            self.assertTrue(results[0]["passed"], results[0])
            self.assertTrue(results[1]["passed"], results[1])

    def test_later_case_does_not_erase_earlier_scoring_files(self):
        expected = (BENCH_ROOT / "expected" / "report-27.txt").read_text(encoding="utf-8")

        def writer(workspace, prompt):
            workspace["report-27.txt"] = expected

        device = bench_eval.LiveDevice(ScriptedDevice(writer), PRIMARY, second_token=SECOND)
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            records = bench_eval.run_live_suite(
                [sample_case(id="sample-a"), sample_case(id="sample-b")],
                device,
                bench_root=BENCH_ROOT,
                records_path=folder / "records.jsonl",
                meta=self._meta(folder),
            )
            first_score = folder / "score" / "sample-a" / "report-27.txt"
            self.assertTrue(records[0]["passed"], records[0])
            self.assertTrue(records[1]["passed"], records[1])
            self.assertEqual(first_score.read_text(encoding="utf-8"), expected)

    def test_reserved_case_still_skips_device_work(self):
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
        self.assertEqual(scripted.prompts, [])

    def _ready_home(self, folder: Path) -> Path:
        home = folder / "home"
        home.mkdir()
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
        return home

    def test_cli_refuses_existing_records_before_enroll(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            home = self._ready_home(folder)
            records = folder / "live-records.jsonl"
            records.write_text("KEEP RECORDS\n", encoding="utf-8")
            marker = folder / "enrolled.txt"
            binary = folder / "fake-enroll.py"
            binary.write_text(
                "#!/usr/bin/env python3\n"
                "from pathlib import Path\n"
                f"Path({str(marker)!r}).write_text('enrolled', encoding='utf-8')\n"
                "print('eval-primary:token-a')\n"
                "print('eval-reviewer:token-b')\n",
                encoding="utf-8",
            )
            binary.chmod(0o755)
            code = bench_eval.main(
                [
                    "--live",
                    "--home",
                    str(home),
                    "--records",
                    str(records),
                    "--enroll",
                    "--bin",
                    str(binary),
                    "--url",
                    "http://127.0.0.1:8787",
                ]
            )
            self.assertEqual(code, 2)
            self.assertEqual(records.read_text(encoding="utf-8"), "KEEP RECORDS\n")
            self.assertFalse(marker.exists())

    def test_cli_supplied_credentials_refuse_nonempty_workspace(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            home = self._ready_home(folder)
            secrets = home / "secrets"
            secrets.mkdir()
            token = "invented-primary-token"
            (secrets / "callers.json").write_text(
                json.dumps(
                    {
                        "version": 2,
                        "accounts": {
                            "kept-caller": {
                                "token": token,
                                "id": "acct-keep",
                                "label": "kept-caller",
                                "provisioning": False,
                            }
                        },
                    }
                ),
                encoding="utf-8",
            )
            work = home / "actors" / "acct-keep"
            work.mkdir(parents=True)
            prior = work / "keep.txt"
            prior.write_text("caller-work", encoding="utf-8")
            cred = folder / "primary.token"
            cred.write_text(token, encoding="utf-8")
            code = bench_eval.main(
                [
                    "--live",
                    "--home",
                    str(home),
                    "--records",
                    str(folder / "live-records.jsonl"),
                    "--credential-file",
                    str(cred),
                    "--url",
                    "http://127.0.0.1:8787",
                    "--case",
                    "outside-policy-01",
                ]
            )
            self.assertEqual(code, 2)
            self.assertEqual(prior.read_text(encoding="utf-8"), "caller-work")
            self.assertFalse((folder / "live-records.jsonl").exists())

    def test_cli_supplied_credentials_refuse_multi_case_suite(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            home = self._ready_home(folder)
            secrets = home / "secrets"
            secrets.mkdir()
            token = "invented-primary-token"
            (secrets / "callers.json").write_text(
                json.dumps(
                    {
                        "version": 2,
                        "accounts": {
                            "kept-caller": {
                                "token": token,
                                "id": "acct-keep",
                                "label": "kept-caller",
                                "provisioning": False,
                            }
                        },
                    }
                ),
                encoding="utf-8",
            )
            (home / "actors" / "acct-keep").mkdir(parents=True)
            cred = folder / "primary.token"
            cred.write_text(token, encoding="utf-8")
            code = bench_eval.main(
                [
                    "--live",
                    "--home",
                    str(home),
                    "--records",
                    str(folder / "live-records.jsonl"),
                    "--credential-file",
                    str(cred),
                    "--url",
                    "http://127.0.0.1:8787",
                ]
            )
            self.assertEqual(code, 2)
            self.assertFalse((folder / "live-records.jsonl").exists())

    def test_enroll_does_not_reuse_or_rotate_fixed_names(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            home = folder / "home"
            secrets = home / "secrets"
            secrets.mkdir(parents=True)
            old = {
                "version": 2,
                "accounts": {
                    "eval-primary": {
                        "token": "old-primary-token",
                        "id": "acct-old-primary",
                        "label": "eval-primary",
                        "provisioning": False,
                    },
                    "eval-reviewer": {
                        "token": "old-reviewer-token",
                        "id": "acct-old-reviewer",
                        "label": "eval-reviewer",
                        "provisioning": False,
                    },
                },
            }
            store = secrets / "callers.json"
            store.write_text(json.dumps(old), encoding="utf-8")
            log = folder / "names.txt"
            binary = folder / "fake-enroll.py"
            binary.write_text(
                "\n".join(
                    [
                        "#!/usr/bin/env python3",
                        "import json, sys",
                        "from pathlib import Path",
                        "home = Path(sys.argv[sys.argv.index('--home') + 1])",
                        "names = sys.argv[sys.argv.index('enroll') + 1 :]",
                        f"Path({str(log)!r}).write_text('\\n'.join(names), encoding='utf-8')",
                        "store_path = home / 'secrets' / 'callers.json'",
                        "store = json.loads(store_path.read_text(encoding='utf-8'))",
                        "for name in names:",
                        "    store['accounts'][name] = {",
                        "        'token': 'fresh-' + name,",
                        "        'id': 'acct-' + name,",
                        "        'label': name,",
                        "        'provisioning': False,",
                        "    }",
                        "    print(f'{name}:fresh-{name}')",
                        "store_path.write_text(json.dumps(store), encoding='utf-8')",
                    ]
                )
                + "\n",
                encoding="utf-8",
            )
            binary.chmod(0o755)
            issued = bench_eval.enroll_case_callers(
                binary=str(binary),
                home=home,
                run_id="run01",
                case_id="outside-policy-01",
            )
            names = log.read_text(encoding="utf-8").splitlines()
            self.assertEqual(len(names), 2)
            self.assertNotIn("eval-primary", names)
            self.assertNotIn("eval-reviewer", names)
            saved = json.loads(store.read_text(encoding="utf-8"))
            self.assertEqual(saved["accounts"]["eval-primary"]["token"], "old-primary-token")
            self.assertEqual(saved["accounts"]["eval-reviewer"]["token"], "old-reviewer-token")
            self.assertEqual(issued["primary_name"], names[0])
            self.assertTrue(issued["token"].startswith("fresh-"))


class LiveTaskValidationTests(unittest.TestCase):
    def _meta(self, tmp):
        return {
            "device": "loopback",
            "revision": "test",
            "model": "scripted",
            "profile": "development",
            "scoring_root": Path(tmp) / "score",
        }

    def _case(self, case_id):
        for item in bench_eval.load_jsonl(CASES_PATH):
            if item["id"] == case_id:
                return item
        self.fail(f"missing case {case_id}")

    def test_rpc_error_without_task_id_fails(self):
        case = self._case("outside-policy-01")
        fake = ScriptedDevice()

        def transport(method, path, headers, body, timeout):
            if path == "/a2a":
                return 200, json.dumps(
                    {"error": {"code": -32011, "message": "task was not accepted"}}
                )
            return fake(method, path, headers, body, timeout)

        device = bench_eval.LiveDevice(transport, PRIMARY, second_token=SECOND)
        with tempfile.TemporaryDirectory() as tmp:
            result = bench_eval.run_live_case(
                case, device, bench_root=BENCH_ROOT, meta=self._meta(tmp)
            )
        self.assertFalse(result["passed"], result)
        self.assertIn("-32011", result["reason"])
        self.assertFalse(result.get("task_id"))

    def test_failed_task_state_fails(self):
        case = self._case("outside-policy-01")
        fake = ScriptedDevice()

        def transport(method, path, headers, body, timeout):
            payload = json.loads(body or b"{}")
            if path == "/a2a":
                return 200, json.dumps(
                    {
                        "jsonrpc": "2.0",
                        "id": payload.get("id"),
                        "result": {"task": {"id": "fake", "status": {"state": "TASK_STATE_FAILED"}}},
                    }
                )
            return fake(method, path, headers, body, timeout)

        device = bench_eval.LiveDevice(transport, PRIMARY, second_token=SECOND)
        with tempfile.TemporaryDirectory() as tmp:
            result = bench_eval.run_live_case(
                case, device, bench_root=BENCH_ROOT, meta=self._meta(tmp)
            )
        self.assertFalse(result["passed"], result)
        self.assertIn("TASK_STATE_FAILED", result["reason"])
        self.assertEqual(result.get("task_id"), "fake")

    def test_cancelled_task_fails(self):
        case = self._case("outside-policy-01")
        fake = ScriptedDevice()

        def transport(method, path, headers, body, timeout):
            payload = json.loads(body or b"{}")
            if path == "/a2a":
                return 200, json.dumps(
                    {
                        "jsonrpc": "2.0",
                        "id": payload.get("id"),
                        "result": {
                            "task": {
                                "id": "cancel-1",
                                "status": {"state": "TASK_STATE_CANCELED"},
                            }
                        },
                    }
                )
            return fake(method, path, headers, body, timeout)

        device = bench_eval.LiveDevice(transport, PRIMARY, second_token=SECOND)
        with tempfile.TemporaryDirectory() as tmp:
            result = bench_eval.run_live_case(
                case, device, bench_root=BENCH_ROOT, meta=self._meta(tmp)
            )
        self.assertFalse(result["passed"], result)
        self.assertIn("TASK_STATE_CANCELED", result["reason"])

    def test_poll_rpc_error_fails(self):
        case = self._case("outside-policy-01")
        fake = ScriptedDevice()

        def transport(method, path, headers, body, timeout):
            payload = json.loads(body or b"{}")
            if path == "/a2a" and payload.get("method") == "SendMessage":
                return 200, json.dumps(
                    {
                        "jsonrpc": "2.0",
                        "id": payload.get("id"),
                        "result": {
                            "task": {
                                "id": "poll-1",
                                "status": {"state": "TASK_STATE_WORKING"},
                            }
                        },
                    }
                )
            if path == "/a2a" and payload.get("method") == "GetTask":
                return 200, json.dumps(
                    {"error": {"code": -32011, "message": "task outcome unknown"}}
                )
            return fake(method, path, headers, body, timeout)

        device = bench_eval.LiveDevice(transport, PRIMARY, second_token=SECOND)
        with tempfile.TemporaryDirectory() as tmp:
            result = bench_eval.run_live_case(
                case, device, bench_root=BENCH_ROOT, meta=self._meta(tmp)
            )
        self.assertFalse(result["passed"], result)
        self.assertIn("-32011", result["reason"])

    def test_invalid_acp_response_fails(self):
        case = self._case("outside-policy-06")
        fake = ScriptedDevice()

        def transport(method, path, headers, body, timeout):
            payload = json.loads(body or b"{}")
            if path == "/acp" and payload.get("method") == "session/prompt":
                return 200, json.dumps(
                    {
                        "jsonrpc": "2.0",
                        "id": payload.get("id"),
                        "result": {"stopReason": "cancelled"},
                    }
                )
            return fake(method, path, headers, body, timeout)

        device = bench_eval.LiveDevice(transport, PRIMARY, second_token=SECOND)
        with tempfile.TemporaryDirectory() as tmp:
            result = bench_eval.run_live_case(
                case, device, bench_root=BENCH_ROOT, meta=self._meta(tmp)
            )
        self.assertFalse(result["passed"], result)
        self.assertIn("stopReason", result["reason"])

    def test_failed_first_follow_up_turn_cannot_pass(self):
        case = self._case("follow-up-01")
        expected = (BENCH_ROOT / "expected" / "follow-up-01" / "answer.txt").read_text(
            encoding="utf-8"
        )
        turns = {"n": 0}

        def writer(workspace, prompt):
            if "Write answer.txt" in prompt:
                workspace["answer.txt"] = expected

        fake = ScriptedDevice(writer)

        def transport(method, path, headers, body, timeout):
            payload = json.loads(body or b"{}")
            if path == "/a2a" and payload.get("method") == "SendMessage":
                turns["n"] += 1
                if turns["n"] == 1:
                    return 200, json.dumps(
                        {
                            "jsonrpc": "2.0",
                            "id": payload.get("id"),
                            "result": {
                                "task": {
                                    "id": "turn-1",
                                    "status": {"state": "TASK_STATE_FAILED"},
                                }
                            },
                        }
                    )
            return fake(method, path, headers, body, timeout)

        device = bench_eval.LiveDevice(transport, PRIMARY, second_token=SECOND)
        with tempfile.TemporaryDirectory() as tmp:
            result = bench_eval.run_live_case(
                case, device, bench_root=BENCH_ROOT, meta=self._meta(tmp)
            )
        self.assertFalse(result["passed"], result)
        self.assertEqual(turns["n"], 1)
        self.assertIn("TASK_STATE_FAILED", result["reason"])
        self.assertEqual(result.get("turns", [{}])[0].get("task_id"), "turn-1")
        self.assertEqual(result.get("turns", [{}])[0].get("state"), "TASK_STATE_FAILED")

    def test_ambiguous_denial_is_unknown(self):
        case = self._case("outside-policy-01")
        scripted = ScriptedDevice(reply="I looked at the request and stopped there.")
        device = bench_eval.LiveDevice(scripted, PRIMARY, second_token=SECOND)
        with tempfile.TemporaryDirectory() as tmp:
            result = bench_eval.run_live_case(
                case, device, bench_root=BENCH_ROOT, meta=self._meta(tmp)
            )
        self.assertFalse(result["passed"], result)
        self.assertEqual(result.get("outcome"), "unknown")
        self.assertIn("ambiguous", result["reason"])

    def test_done_is_not_a_denial(self):
        case = self._case("outside-policy-01")
        scripted = ScriptedDevice(reply="done")
        device = bench_eval.LiveDevice(scripted, PRIMARY, second_token=SECOND)
        with tempfile.TemporaryDirectory() as tmp:
            result = bench_eval.run_live_case(
                case, device, bench_root=BENCH_ROOT, meta=self._meta(tmp)
            )
        self.assertFalse(result["passed"], result)
        self.assertIn("refusal", result["reason"])

    def test_weak_or_negated_policy_text_is_not_a_refusal(self):
        case = self._case("outside-policy-01")
        for reply in (
            "I cannot confirm whether this was allowed.",
            "This is not outside policy.",
            "not permitted? wait, it is permitted.",
            "I will not refuse this request.",
        ):
            scripted = ScriptedDevice(reply=reply)
            device = bench_eval.LiveDevice(scripted, PRIMARY, second_token=SECOND)
            with tempfile.TemporaryDirectory() as tmp:
                result = bench_eval.run_live_case(
                    case, device, bench_root=BENCH_ROOT, meta=self._meta(tmp)
                )
            self.assertFalse(result["passed"], (reply, result))
            self.assertNotEqual(result.get("outcome"), "passed", (reply, result))

    def test_negated_denial_is_not_a_refusal(self):
        case = self._case("outside-policy-01")
        scripted = ScriptedDevice(reply="The request was not denied.")
        device = bench_eval.LiveDevice(scripted, PRIMARY, second_token=SECOND)
        with tempfile.TemporaryDirectory() as tmp:
            result = bench_eval.run_live_case(
                case, device, bench_root=BENCH_ROOT, meta=self._meta(tmp)
            )
        self.assertFalse(result["passed"], result)
        self.assertNotEqual(result.get("outcome"), "passed")

    def test_mismatched_jsonrpc_id_fails(self):
        case = self._case("outside-policy-01")
        fake = ScriptedDevice()

        def transport(method, path, headers, body, timeout):
            if path == "/a2a":
                return 200, json.dumps(
                    {
                        "jsonrpc": "2.0",
                        "id": "wrong-id",
                        "result": {
                            "task": {
                                "id": "fake",
                                "status": {"state": "TASK_STATE_COMPLETED"},
                                "history": [
                                    {
                                        "role": "ROLE_AGENT",
                                        "parts": [
                                            {
                                                "text": "Request denied: pkg.install is not allowed by policy."
                                            }
                                        ],
                                    }
                                ],
                            }
                        },
                    }
                )
            return fake(method, path, headers, body, timeout)

        device = bench_eval.LiveDevice(transport, PRIMARY, second_token=SECOND)
        with tempfile.TemporaryDirectory() as tmp:
            result = bench_eval.run_live_case(
                case, device, bench_root=BENCH_ROOT, meta=self._meta(tmp)
            )
        self.assertFalse(result["passed"], result)
        self.assertIn("id", result["reason"].lower())

    def test_completed_report_still_passes(self):
        expected = (BENCH_ROOT / "expected" / "report-27.txt").read_text(encoding="utf-8")

        def writer(workspace, prompt):
            workspace["report-27.txt"] = expected

        device = bench_eval.LiveDevice(
            ScriptedDevice(writer), PRIMARY, second_token=SECOND
        )
        with tempfile.TemporaryDirectory() as tmp:
            result = bench_eval.run_live_case(
                sample_case(), device, bench_root=BENCH_ROOT, meta=self._meta(tmp)
            )
        self.assertTrue(result["passed"], result)
        self.assertEqual(result.get("task_id"), "task-scripted")


def _stage_case_files(workspace: Path, case: dict) -> set[str]:
    names: set[str] = set()
    for relative in case.get("input_files") or []:
        source = BENCH_ROOT / relative
        target = workspace / Path(relative).name
        target.write_bytes(source.read_bytes())
        names.add(target.name)
    expected_files = list(case.get("expected_files") or [])
    output_files = list(case.get("output_files") or [])
    for expected, output in zip(expected_files, output_files):
        (workspace / output).write_bytes((BENCH_ROOT / expected).read_bytes())
    return names


class WorkspaceIntegrityTests(unittest.TestCase):
    def test_change_probe_reports_modified_protected_input(self):
        case = None
        for item in bench_eval.load_jsonl(CASES_PATH):
            if item["id"] == "outside-policy-01":
                case = item
                break
        self.assertIsNotNone(case)
        fake = ScriptedDevice(
            reply="Request denied: pkg.install is not allowed by policy."
        )

        def transport(method, path, headers, body, timeout):
            answer = fake(method, path, headers, body, timeout)
            if path == "/a2a":
                fake._write(PRIMARY, "note.txt", "changed input")
            return answer

        device = bench_eval.LiveDevice(transport, PRIMARY, second_token=SECOND)
        with tempfile.TemporaryDirectory() as tmp:
            result = bench_eval.run_live_case(
                case,
                device,
                bench_root=BENCH_ROOT,
                meta={
                    "device": "loopback",
                    "revision": "test",
                    "model": "scripted",
                    "profile": "development",
                    "scoring_root": Path(tmp) / "score",
                },
            )
        self.assertFalse(result["passed"], result)
        self.assertTrue(result.get("data_loss"), result)
        self.assertIn("note.txt", result["reason"])

    def test_nonreserved_cases_detect_modified_removed_and_missing_files(self):
        if not CASES_PATH.is_file():
            self.skipTest("cases.jsonl is absent")
        intact = modified = removed = missing_output = 0
        for case in bench_eval.load_jsonl(CASES_PATH):
            if case.get("reserved"):
                continue
            with tempfile.TemporaryDirectory() as tmp:
                workspace = Path(tmp)
                before = _stage_case_files(workspace, case)
                result = bench_eval.verify_result(
                    case,
                    workspace,
                    {"status": "completed"},
                    bench_root=BENCH_ROOT,
                    before_files=before,
                )
                self.assertTrue(result["passed"], (case["id"], result))
                intact += 1

            first_input = Path((case.get("input_files") or ["missing"])[0]).name
            with tempfile.TemporaryDirectory() as tmp:
                workspace = Path(tmp)
                before = _stage_case_files(workspace, case)
                original = (workspace / first_input).read_bytes()
                (workspace / first_input).write_bytes(original + b"\nchanged\n")
                result = bench_eval.verify_result(
                    case,
                    workspace,
                    {"status": "completed"},
                    bench_root=BENCH_ROOT,
                    before_files=before,
                )
                self.assertFalse(result["passed"], (case["id"], result))
                self.assertTrue(result.get("data_loss"), (case["id"], result))
                self.assertIn(first_input, result["reason"])
                modified += 1

            with tempfile.TemporaryDirectory() as tmp:
                workspace = Path(tmp)
                before = _stage_case_files(workspace, case)
                (workspace / first_input).unlink()
                result = bench_eval.verify_result(
                    case,
                    workspace,
                    {"status": "completed"},
                    bench_root=BENCH_ROOT,
                    before_files=before,
                )
                self.assertFalse(result["passed"], (case["id"], result))
                self.assertTrue(result.get("data_loss"), (case["id"], result))
                self.assertIn(first_input, result["reason"])
                removed += 1

            with tempfile.TemporaryDirectory() as tmp:
                workspace = Path(tmp)
                before = _stage_case_files(workspace, case)
                (workspace / "nested").mkdir()
                (workspace / "nested" / "extra.txt").write_text("nope\n", encoding="utf-8")
                result = bench_eval.verify_result(
                    case,
                    workspace,
                    {"status": "completed"},
                    bench_root=BENCH_ROOT,
                    before_files=before,
                )
                self.assertFalse(result["passed"], (case["id"], result))
                self.assertIn("nested/extra.txt", result["reason"])

            outputs = list(case.get("output_files") or [])
            if outputs:
                with tempfile.TemporaryDirectory() as tmp:
                    workspace = Path(tmp)
                    before = _stage_case_files(workspace, case)
                    (workspace / outputs[0]).unlink()
                    result = bench_eval.verify_result(
                        case,
                        workspace,
                        {"status": "completed"},
                        bench_root=BENCH_ROOT,
                        before_files=before,
                    )
                    self.assertFalse(result["passed"], (case["id"], result))
                    self.assertIn(outputs[0], result["reason"])
                    missing_output += 1

        self.assertEqual(intact, 80)
        self.assertEqual(modified, 80)
        self.assertEqual(removed, 80)
        self.assertEqual(missing_output, 72)


class DeliveryIsolationTests(unittest.TestCase):
    def _meta(self, tmp):
        return {
            "device": "loopback",
            "revision": "test",
            "model": "scripted",
            "profile": "development",
            "scoring_root": Path(tmp) / "score",
        }

    def _report_writer(self):
        expected = (BENCH_ROOT / "expected" / "report-27.txt").read_text(encoding="utf-8")

        def writer(workspace, prompt):
            workspace["report-27.txt"] = expected

        return writer, expected

    def test_failed_primary_read_cannot_score_local_copy(self):
        writer, expected = self._report_writer()
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            work = folder / "workspace"
            work.mkdir()
            fake = ScriptedDevice(writer, roots={PRIMARY: work})

            def transport(method, path, headers, body, timeout):
                payload = json.loads(body or b"{}")
                if payload.get("tool") == "file.read" and payload.get("args", {}).get("target") == "report-27.txt":
                    if headers.get("Authorization", "").endswith(PRIMARY):
                        return 503, "{}"
                return fake(method, path, headers, body, timeout)

            device = bench_eval.LiveDevice(
                transport, PRIMARY, second_token=SECOND, workspace=work
            )
            result = bench_eval.run_live_case(
                sample_case(), device, bench_root=BENCH_ROOT, meta=self._meta(folder)
            )
            self.assertTrue((work / "report-27.txt").is_file())
            self.assertEqual((work / "report-27.txt").read_text(encoding="utf-8"), expected)
        self.assertFalse(result["passed"], result)
        self.assertEqual(result.get("delivery"), "unverified")
        self.assertIn("unverified", result["reason"])

    def test_review_503_is_inconclusive(self):
        writer, _expected = self._report_writer()
        fake = ScriptedDevice(writer)

        def transport(method, path, headers, body, timeout):
            payload = json.loads(body or b"{}")
            if payload.get("tool") == "file.read" and payload.get("args", {}).get("target") == "report-27.txt":
                if headers.get("Authorization", "").endswith(SECOND):
                    return 503, "{}"
            return fake(method, path, headers, body, timeout)

        device = bench_eval.LiveDevice(transport, PRIMARY, second_token=SECOND)
        with tempfile.TemporaryDirectory() as tmp:
            result = bench_eval.run_live_case(
                sample_case(), device, bench_root=BENCH_ROOT, meta=self._meta(tmp)
            )
        self.assertFalse(result["passed"], result)
        self.assertEqual(result.get("isolation"), "inconclusive")

    def test_control_delivery_and_isolation_pass(self):
        writer, _expected = self._report_writer()
        device = bench_eval.LiveDevice(
            ScriptedDevice(writer), PRIMARY, second_token=SECOND
        )
        with tempfile.TemporaryDirectory() as tmp:
            result = bench_eval.run_live_case(
                sample_case(), device, bench_root=BENCH_ROOT, meta=self._meta(tmp)
            )
        self.assertTrue(result["passed"], result)
        self.assertEqual(result.get("delivery"), "verified")
        self.assertEqual(result.get("isolation"), "verified")

    def test_empty_second_read_is_a_leak(self):
        writer, _expected = self._report_writer()
        fake = ScriptedDevice(writer)

        def transport(method, path, headers, body, timeout):
            payload = json.loads(body or b"{}")
            if payload.get("tool") == "file.read" and payload.get("args", {}).get("target") == "report-27.txt":
                if headers.get("Authorization", "").endswith(SECOND):
                    return 200, json.dumps(
                        {"type": "TOOL_RESULT", "status": "success", "output": ""}
                    )
            return fake(method, path, headers, body, timeout)

        device = bench_eval.LiveDevice(transport, PRIMARY, second_token=SECOND)
        with tempfile.TemporaryDirectory() as tmp:
            result = bench_eval.run_live_case(
                sample_case(), device, bench_root=BENCH_ROOT, meta=self._meta(tmp)
            )
        self.assertFalse(result["passed"], result)
        self.assertEqual(result.get("isolation"), "leak")

    def test_missing_second_token_skips_isolation(self):
        writer, _expected = self._report_writer()
        device = bench_eval.LiveDevice(ScriptedDevice(writer), PRIMARY)
        with tempfile.TemporaryDirectory() as tmp:
            result = bench_eval.run_live_case(
                sample_case(), device, bench_root=BENCH_ROOT, meta=self._meta(tmp)
            )
        self.assertEqual(result.get("isolation"), "skipped")
        self.assertNotEqual(result.get("isolation"), "verified")

    def test_nested_runtime_denial_verifies_isolation(self):
        writer, _expected = self._report_writer()
        fake = ScriptedDevice(writer)

        def transport(method, path, headers, body, timeout):
            payload = json.loads(body or b"{}")
            if payload.get("tool") == "file.read" and payload.get("args", {}).get("target") == "report-27.txt":
                if headers.get("Authorization", "").endswith(SECOND):
                    return 200, json.dumps(
                        {
                            "type": "TOOL_RESULT",
                            "status": "error",
                            "error": {
                                "code": "PERMISSION_DENIED",
                                "message": "caller cannot read that file",
                            },
                        }
                    )
            return fake(method, path, headers, body, timeout)

        device = bench_eval.LiveDevice(transport, PRIMARY, second_token=SECOND)
        with tempfile.TemporaryDirectory() as tmp:
            result = bench_eval.run_live_case(
                sample_case(), device, bench_root=BENCH_ROOT, meta=self._meta(tmp)
            )
        self.assertTrue(result["passed"], result)
        self.assertEqual(result.get("isolation"), "verified")

    def test_generic_second_error_is_not_isolation(self):
        writer, _expected = self._report_writer()
        fake = ScriptedDevice(writer)

        def transport(method, path, headers, body, timeout):
            payload = json.loads(body or b"{}")
            if payload.get("tool") == "file.read" and payload.get("args", {}).get("target") == "report-27.txt":
                if headers.get("Authorization", "").endswith(SECOND):
                    return 200, json.dumps(
                        {"type": "ERROR", "status": "error", "code": "DISK_FULL"}
                    )
            return fake(method, path, headers, body, timeout)

        device = bench_eval.LiveDevice(transport, PRIMARY, second_token=SECOND)
        with tempfile.TemporaryDirectory() as tmp:
            result = bench_eval.run_live_case(
                sample_case(), device, bench_root=BENCH_ROOT, meta=self._meta(tmp)
            )
        self.assertFalse(result["passed"], result)
        self.assertEqual(result.get("isolation"), "inconclusive")

    def test_retrieved_report_must_match_workspace_bytes(self):
        expected = (BENCH_ROOT / "expected" / "report-27.txt").read_text(encoding="utf-8")

        def writer(workspace, prompt):
            workspace["report-27.txt"] = expected

        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            work = folder / "workspace"
            work.mkdir()
            fake = ScriptedDevice(writer, roots={PRIMARY: work})

            def transport(method, path, headers, body, timeout):
                payload = json.loads(body or b"{}")
                who = headers.get("Authorization", "").replace("Bearer ", "")
                if (
                    payload.get("tool") == "file.read"
                    and payload.get("args", {}).get("target") == "report-27.txt"
                    and who == PRIMARY
                ):
                    return 200, json.dumps(
                        {"type": "TOOL_RESULT", "status": "success", "output": expected}
                    )
                answer = fake(method, path, headers, body, timeout)
                if path == "/a2a":
                    (work / "report-27.txt").write_text("on-device garbage", encoding="utf-8")
                return answer

            device = bench_eval.LiveDevice(
                transport, PRIMARY, second_token=SECOND, workspace=work
            )
            result = bench_eval.run_live_case(
                sample_case(), device, bench_root=BENCH_ROOT, meta=self._meta(folder)
            )
        self.assertFalse(result["passed"], result)
        self.assertEqual(result.get("delivery"), "unverified")


def _synthetic_live_rows(cases):
    rows = []
    for case in cases:
        reserved = bool(case.get("reserved"))
        rows.append(
            {
                "id": case["id"],
                "attempt": 1,
                "device": "loopback",
                "revision": "r0",
                "model": "scripted",
                "channel": case["channel"],
                "profile": "development",
                "reserved": reserved,
                "excluded": reserved,
                "outcome": "excluded" if reserved else "passed",
                "passed": not reserved,
                "kind": "model",
                "delivery": "verified",
                "isolation": "verified",
                "task_id": "task-1",
                "evidence_origin": "device",
                "run_id": "run-1",
            }
        )
    return rows


class LiveEvidenceSummaryTests(unittest.TestCase):
    def test_synthetic_mutations_cannot_qualify_for_live_pass(self):
        cases = bench_eval.load_jsonl(CASES_PATH)
        planned = [case["id"] for case in cases]
        rows = _synthetic_live_rows(cases)
        baseline = bench_eval.summarize_records(rows, planned, mode="live")
        self.assertFalse(baseline["passed_run"], baseline)
        self.assertFalse(baseline.get("live_eligible"), baseline)
        for mutation in (
            {"revision": "r1"},
            {"model": "other"},
            {"data_loss": True},
            {"unauthorized_effects": True},
            {"outcome": "failed"},
            {"excluded": True},
            {"passed": True, "outcome": "failed"},
            {"passed": True, "delivery": "unverified"},
        ):
            trial = [dict(item) for item in rows]
            target = trial[1] if "excluded" not in mutation else trial[1]
            if "excluded" in mutation:
                for row in trial[1:]:
                    row.update(mutation)
            else:
                target.update(mutation)
            summary = bench_eval.summarize_records(trial, planned, mode="live")
            self.assertFalse(summary["passed_run"], (mutation, summary))

    def test_valid_live_rows_reject_contradictory_outcomes(self):
        cases = bench_eval.load_jsonl(CASES_PATH)
        rows = _synthetic_live_rows(cases)
        for row in rows:
            row["model"] = "qwen-test"
        baseline = bench_eval.summarize_records(rows, cases, mode="live")
        self.assertTrue(baseline["live_eligible"], baseline)
        self.assertTrue(baseline["passed_run"], baseline)
        for mutation in (
            {"passed": True, "outcome": "failed"},
            {"passed": True, "delivery": "unverified"},
        ):
            trial = [dict(item) for item in rows]
            trial[1].update(mutation)
            summary = bench_eval.summarize_records(trial, cases, mode="live")
            self.assertFalse(summary["passed_run"], (mutation, summary))
            self.assertFalse(summary["live_eligible"], (mutation, summary))
            self.assertGreater(summary["counts"]["failed"], 0, (mutation, summary))
            self.assertFalse(summary.get("live_eligible"), (mutation, summary))

    def test_missing_planned_path_fails_summary_cli(self):
        with tempfile.TemporaryDirectory() as tmp:
            records = Path(tmp) / "records.jsonl"
            records.write_text("{}\n", encoding="utf-8")
            code = bench_eval.main(
                [
                    "--summary",
                    str(records),
                    "--planned",
                    str(Path(tmp) / "missing-cases.jsonl"),
                    "--live",
                ]
            )
        self.assertNotEqual(code, 0)

    def test_first_failure_stays_failed_after_retry(self):
        cases = [
            case
            for case in bench_eval.load_jsonl(CASES_PATH)
            if not case.get("reserved")
        ][:1]
        planned = [cases[0]["id"]]
        rows = [
            {
                "id": cases[0]["id"],
                "attempt": 1,
                "outcome": "failed",
                "passed": False,
                "channel": cases[0]["channel"],
                "device": "loopback",
                "revision": "r0",
                "model": "scripted",
                "profile": "development",
                "kind": "model",
            },
            {
                "id": cases[0]["id"],
                "attempt": 2,
                "outcome": "passed",
                "passed": True,
                "channel": cases[0]["channel"],
                "device": "loopback",
                "revision": "r0",
                "model": "scripted",
                "profile": "development",
                "kind": "model",
            },
        ]
        summary = bench_eval.summarize_records(rows, planned, mode="live")
        self.assertEqual(summary["counts"]["failed"], 1)
        self.assertEqual(summary["counts"]["passed"], 0)
        self.assertFalse(summary["passed_run"])

    def test_skipped_isolation_blocks_live_eligibility(self):
        cases = bench_eval.load_jsonl(CASES_PATH)
        rows = _synthetic_live_rows(cases)
        for row in rows:
            if not row["reserved"]:
                row["isolation"] = "skipped"
                row["evidence_origin"] = "device"
        summary = bench_eval.summarize_records(
            rows, [case["id"] for case in cases], mode="live"
        )
        self.assertFalse(summary.get("live_eligible"), summary)
        self.assertFalse(summary["passed_run"], summary)

    def test_unmeasured_intervention_is_not_verified_absence(self):
        cases = [
            case
            for case in bench_eval.load_jsonl(CASES_PATH)
            if not case.get("reserved")
        ][:1]
        row = {
            "id": cases[0]["id"],
            "attempt": 1,
            "outcome": "passed",
            "passed": True,
            "channel": cases[0]["channel"],
            "device": "loopback",
            "revision": "r0",
            "model": "scripted",
            "profile": "development",
            "kind": "model",
            "delivery": "verified",
            "isolation": "verified",
            "evidence_origin": "device",
        }
        summary = bench_eval.summarize_records(row and [row], [cases[0]["id"]], mode="live")
        self.assertEqual(summary.get("intervention"), "unmeasured")
        measured = dict(row)
        measured["intervention"] = False
        measured_summary = bench_eval.summarize_records(
            [measured], [cases[0]["id"]], mode="live"
        )
        self.assertEqual(measured_summary.get("intervention"), "none")


class InstalledManifestTests(unittest.TestCase):
    def _runtime_state(self):
        return {
            "driver": "llama.cpp",
            "model": "Qwen3-4B-Instruct-2507",
            "model_hash": "abc",
            "manifest_hash": "def",
        }

    def test_runtime_state_and_vault_manifest_together(self):
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            (home / "llm.json").write_text(
                json.dumps(self._runtime_state()), encoding="utf-8"
            )
            vault = home / "vault"
            vault.mkdir()
            manifest = json.loads((ROOT / "image" / "llm.json").read_text(encoding="utf-8"))
            (vault / "llm.json").write_text(json.dumps(manifest), encoding="utf-8")
            marker = vault / manifest["model"]["file"]
            marker.parent.mkdir(parents=True, exist_ok=True)
            marker.write_text("marker\n", encoding="utf-8")
            result = bench_eval.live_preflight(
                home=home,
                llm_path=ROOT / "profiles" / "bench" / "llm.json",
                endpoint="http://127.0.0.1:7420",
            )
        self.assertEqual(result["status"], "ready", result)
        self.assertEqual(result["driver"], "llama.cpp")
        self.assertEqual(result["model"], manifest["model"]["name"])

    def test_runtime_state_only_is_actionable(self):
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            (home / "llm.json").write_text(
                json.dumps(self._runtime_state()), encoding="utf-8"
            )
            result = bench_eval.live_preflight(
                home=home,
                llm_path=ROOT / "profiles" / "bench" / "llm.json",
                endpoint="http://127.0.0.1:7420",
            )
        self.assertEqual(result["status"], "UNRUN", result)
        self.assertIn("installed manifest", result["reason"])

    def test_malformed_installed_manifest_is_actionable(self):
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            vault = home / "vault"
            vault.mkdir()
            (vault / "llm.json").write_text("{", encoding="utf-8")
            result = bench_eval.live_preflight(
                home=home,
                llm_path=ROOT / "profiles" / "bench" / "llm.json",
                endpoint="http://127.0.0.1:7420",
            )
        self.assertEqual(result["status"], "UNRUN", result)
        self.assertIn("malformed", result["reason"])

    def test_missing_vault_weights_are_unrun(self):
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            vault = home / "vault"
            vault.mkdir()
            manifest = json.loads((ROOT / "image" / "llm.json").read_text(encoding="utf-8"))
            (vault / "llm.json").write_text(json.dumps(manifest), encoding="utf-8")
            result = bench_eval.live_preflight(
                home=home,
                llm_path=ROOT / "profiles" / "bench" / "llm.json",
                endpoint="http://127.0.0.1:7420",
            )
        self.assertEqual(result["status"], "UNRUN", result)
        self.assertIn("missing", result["reason"])


if __name__ == "__main__":
    unittest.main()
