"""Confirm a disposable worker's identity, environment and separation on a prepared engine."""
import json
import os
from pathlib import Path
import secrets
import subprocess
import sys
import tempfile

from language_smoke import arguments, setup

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from examples.factory.isolation import probe


def validate(root, options):
    binary, factory = setup(root, options, "probe")
    cfg = factory / "runtime.json"
    cfg.write_text(json.dumps({**json.loads(cfg.read_text()), "inline_python": True}))
    status = json.loads(subprocess.check_output([*binary, "do", "sandbox.status"]))
    if status["status"] != "connected" or not status["jobs_eligible"] or status["backend"] != options.backend:
        raise RuntimeError(status)
    payload = json.dumps(probe(options.backend))
    for name in ("first", "second"):
        result = json.loads(subprocess.check_output(
            [*binary, "do", "sandbox.run", name, "--text", payload],
            env={**os.environ, "FACTORY_TEST_SENTINEL": secrets.token_hex(12)}, timeout=420))
        if result.get("verified") is not True or result.get("cleanup") != "clear":
            raise RuntimeError(result)
    monitor = json.loads(subprocess.check_output([*binary, "do", "factory.monitor"]))
    assert not monitor["environments"]
    print(options.backend, "two clean non-root runs, no daemon socket or inherited sentinel, cleanup clear")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="factory-isolation-") as folder:
        validate(Path(folder), arguments().parse_args())
