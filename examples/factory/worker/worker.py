#!/usr/bin/env python3
"""Read a unittest log from stdin. Return only the failures that appear in it."""
import json
import re
import sys


def inspect_log(text):
    failures = re.findall(r"^(?:FAIL|ERROR): (.+)$", text, re.MULTILINE)
    summary = re.search(r"^Ran (\d+) tests?\b", text, re.MULTILINE)
    return {"tests_run": int(summary[1]) if summary else None, "failures": failures}


if __name__ == "__main__":
    print(json.dumps(inspect_log(sys.stdin.read())))
