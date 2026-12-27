"""Turn public stdin/stdout examples into a unittest file without executing project code."""
import json
import sys


def generate(cases):
    if (not isinstance(cases, list) or not 1 <= len(cases) <= 12 or
            not all(isinstance(row, dict) and set(row) == {"input", "expect"}
                    and all(isinstance(v, str) and len(v) <= 1024 for v in row.values()) for row in cases)):
        raise ValueError("provide 1 to 12 public input/expect pairs")
    script = '''import contextlib
import io
import runpy
import sys
import unittest
from unittest.mock import patch


class PublicRegression(unittest.TestCase):
    def test_examples(self):
        for row in CASES:
            with self.subTest(example=row), patch.object(sys, "stdin", io.StringIO(row["input"])):
                out = io.StringIO()
                with contextlib.redirect_stdout(out):
                    try:
                        runpy.run_path("worker.py", run_name="__main__")
                    except SystemExit as exc:
                        self.assertIn(exc.code, (None, 0))
                self.assertEqual(out.getvalue().rstrip("\\r\\n"), row["expect"])
'''
    script = script.replace("CASES", ascii(cases))
    if len(script) > 8192:
        raise ValueError("generated tests exceed the file budget")
    return {"test_generated.py": script}


if __name__ == "__main__":
    try:
        print(json.dumps(generate(json.load(sys.stdin))))
    except ValueError as exc:
        print(json.dumps({"error": str(exc)}))
        sys.exit(2)
