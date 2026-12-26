"""Confirm a disposable worker's identity, environment and separation on a prepared engine."""
import json
import os
from pathlib import Path
import secrets
import subprocess
import tempfile

from language_smoke import arguments, setup

CHECK = """import os, pathlib, socket
assert os.geteuid() != 0
assert 'FACTORY_TEST_SENTINEL' not in os.environ
assert not os.path.exists('/var/run/docker.sock')
p = pathlib.Path('/tmp/factory-separation')
assert not p.exists()
p.write_text('temporary')
"""


def validate(root, options):
    binary, factory = setup(root, options, "probe")
    cfg = factory / "runtime.json"
    cfg.write_text(json.dumps({**json.loads(cfg.read_text()), "inline_python": True}))
    status = json.loads(subprocess.check_output([*binary, "do", "sandbox.status"]))
    if status["status"] != "connected" or not status["jobs_eligible"] or status["backend"] != options.backend:
        raise RuntimeError(status)
    code = CHECK
    if options.backend in ("docker", "kata"):
        # Docker Desktop may expose dormant kernel tunnel devices in every namespace.
        code += """for _, name in socket.if_nameindex():
    if name != 'lo':
        flags = int(pathlib.Path('/sys/class/net', name, 'flags').read_text(), 16)
        assert flags & 1 == 0  # IFF_UP
assert not pathlib.Path('/proc/net/route').read_text().splitlines()[1:]
"""
    payload = json.dumps({"python": code + "print('clean')", "expect": "clean"})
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
