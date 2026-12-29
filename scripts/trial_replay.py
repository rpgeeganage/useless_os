#!/usr/bin/env python3
"""Plan one synthetic historical replay without running candidate code."""
import argparse
import json
import re
import sys

DIGEST_RE = re.compile(r"[0-9a-f]{64}\Z")
APPROVED_IMAGES = {
    "sha256:" + "11" * 32,
}
APPROVED_COMMANDS = {
    ("python3", "-B", "worker.py"),
    ("python3", "-B", "-m", "unittest"),
}
MAX_CASES = 12
MAX_INPUT = 1024


class ReplayError(Exception):
    def __init__(self, code):
        self.code = code
        super().__init__(code)


def _digest(value):
    return isinstance(value, str) and DIGEST_RE.fullmatch(value)


def _command(value):
    return isinstance(value, (list, tuple)) and tuple(value) in APPROVED_COMMANDS


def plan(spec):
    if not isinstance(spec, dict):
        return {"status": "unrun", "reason": "invalid_spec"}
    language = spec.get("language")
    if language != "python":
        return {"status": "unrun", "reason": "unknown_language"}
    if spec.get("dependencies") not in (None, [], ()):
        return {"status": "unrun", "reason": "missing_dependencies"}
    image = spec.get("image")
    if image not in APPROVED_IMAGES:
        return {"status": "unrun", "reason": "unapproved_image"}
    if not _digest(spec.get("base_archive")) or not _digest(spec.get("head_archive")):
        return {"status": "unrun", "reason": "wrong_archive"}
    if spec.get("base_archive") == spec.get("head_archive"):
        return {"status": "unrun", "reason": "wrong_archive"}
    corrected = spec.get("corrected_archive")
    if corrected is not None and not _digest(corrected):
        return {"status": "unrun", "reason": "wrong_archive"}
    suite = spec.get("suite")
    entry = spec.get("entrypoint")
    if not _command(suite) or not _command(entry):
        return {"status": "unrun", "reason": "unsupported_command"}
    if spec.get("shell") or spec.get("options"):
        return {"status": "unrun", "reason": "unsupported_command"}
    cases = spec.get("cases")
    if not isinstance(cases, list) or not 1 <= len(cases) <= MAX_CASES:
        return {"status": "unrun", "reason": "invalid_cases"}
    worker = []
    evaluator = []
    for case in cases:
        if not isinstance(case, dict) or set(case) != {"input", "expect"}:
            return {"status": "unrun", "reason": "invalid_cases"}
        raw, expect = case["input"], case["expect"]
        if not isinstance(raw, str) or not isinstance(expect, str):
            return {"status": "unrun", "reason": "invalid_cases"}
        if len(raw.encode("utf-8")) > MAX_INPUT or len(expect.encode("utf-8")) > MAX_INPUT:
            return {"status": "unrun", "reason": "invalid_cases"}
        worker.append({"input": raw})
        evaluator.append({"input": raw, "expect": expect})
    env = {
        "image": image,
        "network": "none",
        "user": "1000:1000",
        "memory_mb": 512,
        "cpus": 1,
    }
    descriptors = [
        {"name": "base_suite", "archive": spec["base_archive"], "command": list(suite), "env": env},
        {"name": "head_suite", "archive": spec["head_archive"], "command": list(suite), "env": env},
        {"name": "head_cli", "archive": spec["head_archive"], "command": list(entry),
         "env": env, "inputs": worker},
    ]
    if corrected is not None:
        descriptors.append({
            "name": "corrected_cli", "archive": corrected, "command": list(entry),
            "env": env, "inputs": worker,
        })
    return {
        "status": "planned",
        "environment": env,
        "worker": worker,
        "evaluator": evaluator,
        "descriptors": descriptors,
        "one_input_at_a_time": True,
    }


MAX_STDOUT = 32 * 1024
MAX_SECONDS = 90


def _unrun(reason):
    return {"status": "unrun", "reason": reason, "rows": [], "created": [], "destroyed": []}


def execute(planned, adapter=None, live=False, ticket="ticket-01", digest="00" * 32):
    if planned.get("status") != "planned":
        return _unrun(planned.get("reason", "invalid_spec"))
    if not live:
        return {"status": "planned", "reason": "dry_plan", "rows": [], "created": [], "destroyed": []}
    if adapter is None:
        return _unrun("unconfirmed_isolation")
    created = []
    destroyed = []
    outputs = []
    try:
        for index, item in enumerate(planned["worker"]):
            env_id = adapter.create(planned["environment"])
            if not env_id or env_id in created:
                return _unrun("unconfirmed_isolation")
            created.append(env_id)
            if not adapter.isolation_ok(env_id):
                adapter.destroy(env_id)
                destroyed.append(env_id)
                return {**_unrun("unconfirmed_isolation"), "created": created, "destroyed": destroyed}
            result = adapter.run(env_id, planned["descriptors"][2]["command"], item["input"],
                                 timeout=MAX_SECONDS, limit=MAX_STDOUT)
            adapter.destroy(env_id)
            destroyed.append(env_id)
            if not adapter.cleaned(env_id):
                return {**_unrun("teardown"), "created": created, "destroyed": destroyed}
            if result.get("timeout"):
                return {**_unrun("timeout"), "created": created, "destroyed": destroyed}
            stdout = result.get("stdout", "")
            if result.get("truncated") or len(stdout.encode("utf-8")) > MAX_STDOUT:
                return {**_unrun("truncation"), "created": created, "destroyed": destroyed}
            expect = planned["evaluator"][index]["expect"]
            outputs.append(stdout.rstrip("\r\n") == expect)
    except Exception:
        for env_id in created:
            if env_id not in destroyed:
                adapter.destroy(env_id)
                destroyed.append(env_id)
        return {**_unrun("unsupported_runtime"), "created": created, "destroyed": destroyed}
    flag = not all(outputs)
    rows = [
        {"id": ticket, "arm": "ci", "result": "pass", "digest": digest},
        {"id": ticket, "arm": "private", "result": "flag" if flag else "pass", "digest": digest},
    ]
    return {
        "status": "observed",
        "rows": rows,
        "created": created,
        "destroyed": destroyed,
        "matches": outputs,
        "adjudication": None,
    }


def refund_spec():
    return {
        "language": "python",
        "base_archive": "aa" * 32,
        "head_archive": "bb" * 32,
        "corrected_archive": "cc" * 32,
        "image": "sha256:" + "11" * 32,
        "suite": ["python3", "-B", "-m", "unittest"],
        "entrypoint": ["python3", "-B", "worker.py"],
        "cases": [
            {"input": "50 -8", "expect": "42"},
            {"input": "-7 -3", "expect": "-10"},
        ],
    }


class RefundControl:
    """Fixed synthetic control. It evaluates only the refund arithmetic."""

    FIXES = {"absolute": lambda items: sum(abs(v) for v in items), "signed": sum}

    def __init__(self, fix):
        self.total = self.FIXES[fix]
        self.count = 0

    def create(self, env):
        self.count += 1
        return f"control-{self.count}"

    def isolation_ok(self, env_id):
        return True

    def run(self, env_id, command, raw, timeout, limit):
        return {"stdout": str(self.total([int(part) for part in raw.split()])) + "\n"}

    def destroy(self, env_id):
        pass

    def cleaned(self, env_id):
        return True


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dry-run", action="store_true", default=True)
    parser.add_argument("--live", action="store_true")
    args = parser.parse_args(argv)
    planned = plan(refund_spec())
    if args.live:
        print(json.dumps({"status": "unrun", "reason": "unconfirmed_isolation"}, separators=(",", ":")))
        return 2
    print(json.dumps(execute(planned, live=False), separators=(",", ":")))
    return 0


if __name__ == "__main__":
    sys.exit(main())
