#!/usr/bin/env python3
"""Exercise a real OpenShell project through two temporary, named A2C clients."""
import argparse
import json
import os
from pathlib import Path
import secrets
import shutil
import signal
import subprocess
import tempfile
import time
import urllib.request
import uuid

ROOT = Path(__file__).resolve().parents[1]


def stage(root, source, bad):
    checkout = root / "checkout"
    shutil.copytree(ROOT / "examples/factory/worker", checkout, ignore=shutil.ignore_patterns("__pycache__"))
    if bad:
        (checkout / "test_worker.py").write_text(
            "import unittest\nclass Test(unittest.TestCase):\n    def test_fails(self): self.fail('expected failure')\n"
        )

    def git(*args):
        return subprocess.check_output(["git", *args], cwd=checkout)

    git("init", "-q")
    git("add", "worker.py", "test_worker.py", "Makefile")
    git("-c", "user.name=Factory example", "-c", "user.email=example@example.invalid",
        "-c", "commit.gpgsign=false", "commit", "-qm", "Example worker")
    revision = git("rev-parse", "HEAD").decode().strip()
    dest = source / f"{revision}.tar.gz"
    dest.parent.mkdir(parents=True)
    dest.write_bytes(git("archive", "--format=tar.gz", "--prefix=logs/", revision))
    return {"repo": "local:logs", "revision": revision, "backend": "openshell", "build": "python"}


def verify(root, options):
    home, trusted = root / "device", root / "trusted"
    shutil.copytree(ROOT / "trusted", trusted)
    binary = [str(options.binary.resolve()), "--home", str(home)]
    subprocess.check_output([*binary, "--trusted", str(trusted), "init"])
    subprocess.check_output([*binary, "boot"])
    enrolled = subprocess.check_output([*binary, "enroll", "builder", "observer"], text=True,
                                       env={**os.environ, "USELESS_AUTH_PASSPHRASE": secrets.token_hex(24)})
    tokens = dict(line.split(":", 1) for line in enrolled.splitlines() if line.startswith(("builder:", "observer:")))
    factory = home / "factory"
    factory.mkdir(exist_ok=True)
    if options.github:
        source = {"repo": "https://github.com/rpgeeganage/useless_os", "revision": options.github,
                  "build": "python", "backend": "openshell", "subdir": "examples/factory/worker"}
    else:
        source = stage(root, factory / "sources/logs", options.failing)
    source["build"] = options.builder
    (factory / "openshell.json").write_text(json.dumps({
        "gateway": options.gateway, "image": options.image, "repositories": [source["repo"]]
    }))
    server = subprocess.Popen([*binary, "web", "--listen", "127.0.0.1:0"],
                              stdout=subprocess.PIPE, start_new_session=True)
    session = uuid.uuid4().hex
    name = "log-reviewer"
    client = urllib.request.build_opener(urllib.request.ProxyHandler({}))

    def request(path, payload=None, user="builder"):
        body = None if payload is None else json.dumps(payload).encode()
        headers = {"Authorization": "Bearer " + tokens[user], "Content-Type": "application/json"}
        with client.open(urllib.request.Request("http://" + addr + path, body, headers), timeout=360) as response:
            return json.load(response)

    def call(tool, expected, text=None, *, user="builder", target=True, call_id=None):
        args = {"target": name} if target else {}
        if text is not None:
            args["text"] = text
        response = request("/a2c", {"type": "ACTION", "session_id": session, "seq": 1,
                                   "tool_call_id": call_id or uuid.uuid4().hex, "tool": tool, "args": args}, user)
        if expected == "denied":
            if response.get("status") == "success" or "output" in response:
                raise RuntimeError(f"{tool} unexpectedly allowed for {user}")
            print(f"{tool} ({user}) denied")
            return None
        if response.get("status") != "success":
            raise RuntimeError(f"{tool} failed: {response.get('error', response.get('message'))}")
        value = json.loads(response["output"])
        if value.get("status") not in expected.split():
            raise RuntimeError(f"{tool} returned {value}")
        print(tool, value["status"], flush=True)
        return value

    created = installed = False
    try:
        banner = server.stdout.readline().decode().strip()
        if not banner.startswith("web http://127.0.0.1:") or not banner.rsplit(":", 1)[1].isdigit():
            raise RuntimeError("listener failed")
        addr = banner.removeprefix("web http://")
        tools = {item["name"] for item in request("/a2c/tools")["tools"]}
        needed = {"sandbox.status", "sandbox.create", "factory.build", "factory.test", "factory.install",
                  "factory.plan", "factory.run", "factory.remove", "sandbox.remove"}
        if needed - tools:
            raise RuntimeError(f"missing agent tools: {sorted(needed - tools)}")
        call("sandbox.status", "connected", target=False)
        spec = json.dumps(source)
        call("factory.plan", "sandbox_required", spec)
        created = True
        call("sandbox.create", "created")
        call("sandbox.status", "denied", user="observer")
        call("sandbox.remove", "denied", user="observer")
        call("factory.test", "denied")
        built = call("factory.build", "built", spec, call_id="build-once")
        if call("factory.build", "built", spec, call_id="build-once") != built:
            raise RuntimeError("replay changed the result")
        call("factory.install", "build_incomplete", spec)
        tested = call("factory.test", "failed" if options.failing else "passed")
        if tested["source_sha256"] != built["source_sha256"]:
            raise RuntimeError("unexpected source change")
        if options.failing:
            call("factory.install", "build_incomplete", spec)
            call("factory.run", "denied", "not allowed")
            return
        call("factory.install", "installed", spec)
        installed = True
        call("sandbox.remove", "denied")
        call("factory.run", "denied", "not allowed", user="observer")
        result = call("factory.run", "completed", "FAIL: test_total\nRan 3 tests in 0.1s\n")
        if json.loads(result["output"]) != {"tests_run": 3, "failures": ["test_total"]}:
            raise RuntimeError("worker produced the wrong answer")
        call("sandbox.status", "ready")
    finally:
        try:
            if installed:
                call("factory.remove", "removed")
            if created:
                for _ in range(10):
                    if call("sandbox.remove", "removed removing")["status"] == "removed":
                        break
                    time.sleep(1)
                else:
                    raise RuntimeError("sandbox cleanup pending")
        finally:
            if server.poll() is None:
                os.killpg(server.pid, signal.SIGTERM)
                server.wait(timeout=10)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--gateway", required=True)
    parser.add_argument("--image", required=True)
    parser.add_argument("--binary", type=Path, default=ROOT / "target/debug/useless")
    parser.add_argument("--builder", choices=("python", "make"), default="python")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--failing", action="store_true", help="Verify that a failing suite blocks installation.")
    mode.add_argument("--github", metavar="REVISION", help="Test the published example at this exact revision.")
    options = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="uos-test-") as tmp:
        verify(Path(tmp), options)
    print("Verified the agent workflow and sandbox cleanup.")
