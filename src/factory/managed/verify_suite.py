"""Fixed unittest runner for sandbox use. Project output is untrusted."""
import contextlib
import io
import json
import sys
import unittest


class Recorder(unittest.TestResult):
    def __init__(self):
        super().__init__()
        self.rows = []

    def addSuccess(self, test):
        super().addSuccess(test)
        self.rows.append({"id": test.id(), "result": "pass"})

    def addFailure(self, test, err):
        super().addFailure(test, err)
        self.rows.append({"id": test.id(), "result": "fail"})

    def addError(self, test, err):
        super().addError(test, err)
        self.rows.append({"id": test.id(), "result": "error"})

    def addSkip(self, test, reason):
        super().addSkip(test, reason)
        self.rows.append({"id": test.id(), "result": "skip"})


def main():
    stdout = sys.stdout
    captured = io.StringIO()
    with contextlib.redirect_stdout(captured), contextlib.redirect_stderr(captured):
        suite = unittest.defaultTestLoader.discover(".")
        discovered = suite.countTestCases()
        result = Recorder()
        result.failfast = False
        suite.run(result)
    rows = sorted(result.rows, key=lambda row: row["id"])
    duplicate = len(rows) != len({row["id"] for row in rows})
    early = (
        result.shouldStop
        or result.testsRun != discovered
        or len(rows) != discovered
        or duplicate
        or not rows
    )
    failed = any(row["result"] in ("fail", "error") for row in rows)
    status = 2 if early else 1 if failed else 0
    payload = {
        "completed": len(rows),
        "discovered": discovered,
        "status": status,
        "stopped": early,
        "suite": "unittest",
        "tests": rows,
    }
    encoded = json.dumps(payload, separators=(",", ":"), sort_keys=True)
    if len(encoded.encode()) > 32768:
        status = 2
        encoded = json.dumps(
            {
                "completed": 0,
                "discovered": discovered,
                "status": 2,
                "stopped": True,
                "suite": "unittest",
                "tests": [],
            },
            separators=(",", ":"),
            sort_keys=True,
        )
    stdout.write(encoded)
    stdout.write("\n")
    raise SystemExit(status)


if __name__ == "__main__":
    main()
