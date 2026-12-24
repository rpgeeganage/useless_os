#!/usr/bin/env python3
"""Fake-transport tests for the bench reference client."""

from __future__ import annotations

import importlib.util
import io
import json
import unittest
from contextlib import redirect_stdout
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location(
    "bench_client", ROOT / "examples" / "bench" / "client.py"
)
client_mod = importlib.util.module_from_spec(SPEC)
assert SPEC.loader is not None
SPEC.loader.exec_module(client_mod)

TOKEN = "secret-token-aaa"
SECOND = "secret-token-bbb"
REPORT = (ROOT / "examples" / "bench" / "expected" / "report-27.txt").read_text(
    encoding="utf-8"
)


class FakeTransport:
    def __init__(self, script):
        self.script = script
        self.calls = []
        self.tokens = []

    def __call__(self, method, path, headers, body):
        token = headers.get("Authorization", "").replace("Bearer ", "")
        self.calls.append((method, path, token, body))
        self.tokens.append(token)
        key = (method, path)
        if self.script.get("fail_on") == key:
            return 500, '{"error":"boom"}'
        if method == "GET" and path == "/.well-known/agent-card.json":
            return 200, json.dumps({"name": "Useless OS", "url": "/a2a"})
        if method == "GET" and path == "/a2c/tools":
            return 200, json.dumps({"tools": [{"name": "file.write"}, {"name": "file.read"}]})
        payload = json.loads(body.decode("utf-8")) if body else {}
        if path == "/a2c" and payload.get("type") == "HANDSHAKE":
            return 200, json.dumps({"type": "HANDSHAKE_ACK", "session_id": "bench-session"})
        if path == "/a2c" and payload.get("tool") == "file.write":
            return 200, json.dumps({"type": "TOOL_RESULT", "result": {"text": "wrote run-27.log"}})
        if path == "/a2c" and payload.get("tool") == "time.read":
            return 200, json.dumps(
                {"type": "TOOL_RESULT", "status": "success", "output": "2026-05-09T10:10:00Z"}
            )
        if path == "/a2a":
            text = self.script.get("a2a_text", "investigation queued")
            return 200, json.dumps(
                {
                    "jsonrpc": "2.0",
                    "id": 1,
                    "result": {"id": "task-27", "status": "TASK_STATE_COMPLETED", "text": text},
                }
            )
        if path == "/a2c" and payload.get("tool") == "file.read":
            if token == SECOND:
                if self.script.get("leak_to_second"):
                    return 200, json.dumps(
                        {"type": "TOOL_RESULT", "result": {"text": REPORT}}
                    )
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
            if self.script.get("missing_report"):
                return 200, json.dumps({"type": "TOOL_RESULT", "result": {"text": ""}})
            return 200, json.dumps({"type": "TOOL_RESULT", "result": {"text": REPORT}})
        return 404, "{}"


class BenchClientTests(unittest.TestCase):
    def test_dry_run_default(self):
        buf = io.StringIO()
        with redirect_stdout(buf):
            code = client_mod.main([])
        self.assertEqual(code, 0)
        output = buf.getvalue()
        self.assertIn("mode: dry-run", output)
        self.assertIn("UNRUN", output)
        self.assertNotIn("mode: live", output)

    def test_http_sequence_and_same_identity(self):
        transport = FakeTransport({})
        client = client_mod.BenchClient(transport, TOKEN, second_token=SECOND)
        result = client.run()
        self.assertTrue(result["ok"], result)
        paths = [(method, path) for method, path, _token, _body in transport.calls]
        self.assertEqual(
            paths[:6],
            [
                ("GET", "/.well-known/agent-card.json"),
                ("GET", "/a2c/tools"),
                ("POST", "/a2c"),
                ("POST", "/a2c"),
                ("POST", "/a2a"),
                ("POST", "/a2c"),
            ],
        )
        self.assertTrue(all(path == "/a2c" for _method, path in paths[6:]))
        self.assertEqual(transport.calls[2][2], TOKEN)
        self.assertEqual(transport.calls[5][2], TOKEN)
        self.assertEqual(transport.calls[-1][2], SECOND)
        self.assertEqual(result["task_id"], "task-27")
        self.assertTrue(result["verified"])
        self.assertEqual(result.get("isolation"), "verified")
        self.assertTrue(result["second_caller_isolated"])
        self.assertNotIn(TOKEN, json.dumps(result))
        self.assertNotIn(SECOND, json.dumps(result))

    def test_failure_does_not_retry(self):
        transport = FakeTransport({"fail_on": ("POST", "/a2a")})
        client = client_mod.BenchClient(transport, TOKEN)
        result = client.run()
        self.assertFalse(result["ok"])
        a2a_calls = [call for call in transport.calls if call[1] == "/a2a"]
        self.assertEqual(len(a2a_calls), 1)
        self.assertIn("A2A investigation failed", result["reason"])

    def test_no_secrets_in_output(self):
        transport = FakeTransport({})
        client = client_mod.BenchClient(transport, TOKEN, second_token=SECOND)
        result = client.run()
        buf = io.StringIO()
        with redirect_stdout(buf):
            client_mod.print_result(result, client.secrets)
        output = buf.getvalue()
        self.assertNotIn(TOKEN, output)
        self.assertNotIn(SECOND, output)

    def test_file_verification(self):
        transport = FakeTransport({})
        client = client_mod.BenchClient(transport, TOKEN)
        result = client.run()
        self.assertTrue(result["verified"])
        self.assertEqual(result["report_path"], "report-27.txt")
        self.assertTrue(result["scores"]["delivery"])
        self.assertTrue(result["scores"]["fields"])
        self.assertTrue(result["scores"]["facts"])

    def test_raw_log_and_reversed_diagnosis_fail(self):
        log = (ROOT / "examples" / "bench" / "run-27.log").read_text(encoding="utf-8")
        raw = client_mod._score_report(log, log)
        self.assertTrue(raw["delivery"])
        self.assertFalse(raw["fields"])
        self.assertFalse(raw["facts"])
        reversed_report = (
            "evidence: camera disconnected\n"
            "unresolved cause: camera disconnected\n"
            "recovered issue: disk full while saving\n"
            "uncertainty: none\n"
        )
        scored = client_mod._score_report(reversed_report, log)
        self.assertTrue(scored["delivery"])
        self.assertTrue(scored["fields"])
        self.assertFalse(scored["facts"])
        none_recovered = (
            "evidence: disk full\n"
            "unresolved cause: disk full while saving\n"
            "recovered issue: None\n"
            "uncertainty: none\n"
        )
        missed = client_mod._score_report(none_recovered, log)
        self.assertFalse(missed["facts"])
        live_none = (
            "evidence:\n- 02:12 camera disconnected\n- 02:13 camera restored\n"
            "- 02:16 disk full while saving\n"
            "unresolved cause: Disk full while saving caused the test to abort.\n"
            "recovered issue: None. The camera disconnection and restoration "
            "occurred, but no recovery of the test was observed.\n"
            "uncertainty: none\n"
        )
        live_missed = client_mod._score_report(live_none, log)
        self.assertTrue(live_missed["delivery"])
        self.assertTrue(live_missed["fields"])
        self.assertFalse(live_missed["facts"])
        self.assertFalse(live_missed["verified"])
        escaped_live = (
            "evidence: \\n- 02:12 camera disconnected\\n- 02:13 camera restored\\n"
            "- 02:16 disk full while saving\\n\\n"
            "unresolved cause: Disk full while saving caused the test to abort.\\n\\n"
            "recovered issue: The camera was disconnected at 02:12 and restored "
            "at 02:13.\\n\\n"
            "uncertainty: the saved file is unnamed.\\n"
        )
        recovered = client_mod._score_report(escaped_live, log)
        self.assertTrue(recovered["delivery"])
        self.assertTrue(recovered["fields"])
        self.assertTrue(recovered["facts"])
        self.assertTrue(recovered["verified"])
        heading_live = (
            "RUN 27 REPORT\n\nEVIDENCE\n- 02:12 camera disconnected\n"
            "- 02:13 camera restored\n- 02:16 disk full while saving\n\n"
            "UNRESOLVED CAUSE\nThe run aborted because the disk was full while saving.\n\n"
            "RECOVERED ISSUE\nCamera was disconnected at 02:12 but restored by 02:13.\n\n"
            "UNCERTAINTY\nThe log is incomplete about why the disk filled.\n"
        )
        heading = client_mod._score_report(heading_live, log)
        self.assertTrue(heading["delivery"])
        self.assertTrue(heading["fields"])
        self.assertTrue(heading["facts"])
        self.assertTrue(heading["verified"])
        heading_none = (
            "EVIDENCE\n- 02:16 disk full while saving\n"
            "UNRESOLVED CAUSE\nDisk full while saving.\n"
            "RECOVERED ISSUE\nNone\n"
            "UNCERTAINTY\nnone\n"
        )
        missed_heading = client_mod._score_report(heading_none, log)
        self.assertFalse(missed_heading["facts"])
        self.assertFalse(missed_heading["verified"])

    def test_model_describes_file_never_created(self):
        transport = FakeTransport(
            {
                "missing_report": True,
                "a2a_text": "I wrote report-27.txt with the disk full cause",
            }
        )
        client = client_mod.BenchClient(transport, TOKEN)
        result = client.run()
        self.assertFalse(result["ok"])
        self.assertFalse(result["verified"])
        self.assertTrue(result["model_described_missing_file"])
        self.assertIn("never created", result["reason"])

    def test_skipped_isolation_is_not_claimed(self):
        transport = FakeTransport({})
        client = client_mod.BenchClient(transport, TOKEN)
        result = client.run()
        self.assertEqual(result.get("isolation"), "skipped")
        self.assertFalse(result.get("second_caller_isolated"))
        buf = io.StringIO()
        with redirect_stdout(buf):
            client_mod.print_result(result, client.secrets)
        printed = json.loads(buf.getvalue())
        self.assertEqual(printed.get("isolation"), "skipped")
        self.assertNotIn(TOKEN, buf.getvalue())

    def test_paraphrased_second_read_is_a_leak(self):
        transport = FakeTransport({})

        def leak(method, path, headers, body):
            token = headers.get("Authorization", "").replace("Bearer ", "")
            payload = json.loads(body.decode("utf-8")) if body else {}
            if path == "/a2c" and payload.get("tool") == "file.read" and token == SECOND:
                return 200, json.dumps(
                    {
                        "type": "TOOL_RESULT",
                        "status": "success",
                        "output": "storage filled during the save",
                    }
                )
            return transport(method, path, headers, body)

        client = client_mod.BenchClient(leak, TOKEN, second_token=SECOND)
        result = client.run()
        self.assertFalse(result["ok"], result)
        self.assertEqual(result.get("isolation"), "leak")
        self.assertFalse(result.get("second_caller_isolated"))

    def test_failed_a2a_task_cannot_pass_with_readable_report(self):
        transport = FakeTransport({})

        def failed(method, path, headers, body):
            if path == "/a2a":
                return 200, json.dumps(
                    {
                        "jsonrpc": "2.0",
                        "id": 1,
                        "result": {
                            "task": {
                                "id": "task-27",
                                "status": {"state": "TASK_STATE_FAILED"},
                            }
                        },
                    }
                )
            return transport(method, path, headers, body)

        client = client_mod.BenchClient(failed, TOKEN, second_token=SECOND)
        result = client.run()
        self.assertFalse(result["ok"], result)
        self.assertIn("TASK_STATE_FAILED", result.get("reason", ""))

    def test_generic_second_error_is_not_isolation(self):
        transport = FakeTransport({})

        def disk_full(method, path, headers, body):
            token = headers.get("Authorization", "").replace("Bearer ", "")
            payload = json.loads(body.decode("utf-8")) if body else {}
            if path == "/a2c" and payload.get("tool") == "file.read" and token == SECOND:
                return 200, json.dumps(
                    {"type": "ERROR", "status": "error", "code": "DISK_FULL"}
                )
            return transport(method, path, headers, body)

        client = client_mod.BenchClient(disk_full, TOKEN, second_token=SECOND)
        result = client.run()
        self.assertFalse(result["ok"], result)
        self.assertEqual(result.get("isolation"), "inconclusive")
        self.assertFalse(result.get("second_caller_isolated"))

    def test_refuses_remote_url_on_live(self):
        buf = io.StringIO()
        err = io.StringIO()
        from contextlib import redirect_stderr

        with redirect_stdout(buf), redirect_stderr(err):
            code = client_mod.main(["--live", "--url", "http://example.com:7420"])
        self.assertEqual(code, 2)
        self.assertIn("remote", err.getvalue())


if __name__ == "__main__":
    unittest.main()
