"""Measure in-process Python worker lines in the disposable project test run."""
import dis
import pathlib
import sys
import types
import unittest

worker = pathlib.Path("worker.py").resolve()
seen = set()


def executable(code):
    lines = {n for _, n in dis.findlinestarts(code) if n and n > 0}
    for item in code.co_consts:
        if isinstance(item, types.CodeType):
            lines.update(executable(item))
    return lines


def trace(frame, event, arg):
    if event == "call" and frame.f_code.co_filename.endswith("worker.py"):
        if pathlib.Path(frame.f_code.co_filename).resolve() == worker:
            return record


def record(frame, event, arg):
    if event == "line":
        seen.add(frame.f_lineno)
    return record


lines = executable(compile(worker.read_bytes(), str(worker), "exec"))
sys.settrace(trace)
try:
    result = unittest.TextTestRunner(stream=sys.stdout).run(unittest.defaultTestLoader.discover("."))
finally:
    sys.settrace(None)
if not lines or result.testsRun <= len(result.skipped) or not result.wasSuccessful():
    raise SystemExit(1)
print("\nuos-lines=" + str(100 * len(lines & seen) // len(lines)))
