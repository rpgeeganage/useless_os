#!/usr/bin/env python3
"""Exercise a real managed project through two temporary, named A2C clients."""
import argparse
from http.server import BaseHTTPRequestHandler, HTTPServer
from threading import Thread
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
    source["backend"]=options.backend
    profile = "runtime.json" if options.backend != "openshell" else "openshell.json"
    (factory / profile).write_text(json.dumps({
        "backend": options.backend, "gateway": options.gateway or ("openshell" if options.backend == "openshell" else ""),
        "image": options.image, "repositories": [source["repo"]],
        "inline_python": True, "generate_python": True
    }))
    server = subprocess.Popen([*binary, "web", "--listen", "127.0.0.1:0"],
                              env={k: v for k, v in os.environ.items() if not k.startswith("USELESS_FRONTIER_")},
                              stdout=subprocess.PIPE, start_new_session=True)
    session = uuid.uuid4().hex
    name = "log-reviewer"
    client = urllib.request.build_opener(urllib.request.ProxyHandler({}))

    def request(path, payload=None, user="builder"):
        body = None if payload is None else json.dumps(payload).encode()
        headers = {"Authorization": "Bearer " + tokens[user], "Content-Type": "application/json"}
        with client.open(urllib.request.Request("http://" + addr + path, body, headers), timeout=360) as response:
            return json.load(response)

    def call(tool, expected, text=None, *, user="builder", target=True, call_id=None, alias=None):
        args = {"target": alias or name} if target else {}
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
        if expected == "list":
            return value["jobs"]
        if value.get("status") not in expected.split():
            raise RuntimeError(f"{tool} returned {value}")
        if tool != "factory.status" or value["status"] not in ("queued", "running"):
            print(tool, value["status"], flush=True)
        return value

    def wait(job, expected):
        deadline = time.monotonic() + 360
        while time.monotonic() < deadline:
            result = call("factory.status", "queued running completed failed cancelled interrupted", alias=job)
            if result["status"] in ("queued", "running"):
                time.sleep(0.25)
                continue
            if result["status"] != expected or result["cleanup"] not in ("clear", "not_started"):
                raise RuntimeError(f"unexpected job result: {result}")
            return result
        raise RuntimeError(f"job {job} timed out")

    def generation(code):
        # A scripted loopback provider exercises generation and repair without
        # any API keys, external inference, model downloads or variable spend.
        prompts = []

        class Provider(BaseHTTPRequestHandler):
            def log_message(self, *args):
                pass

            def do_POST(self):
                message = json.loads(self.rfile.read(int(self.headers["Content-Length"])))["messages"][-1]["content"]
                prompts.append(json.loads(message))
                candidate = code["python"] if len(prompts) == 2 else code["python"].replace("a+b", "a-b")
                self.send_response(200)
                self.end_headers()
                self.wfile.write(json.dumps({"choices": [{"message": {"content": candidate}}]}).encode())

        spec = json.dumps({"goal": "Implement add(a,b) and print the sum of two integers from stdin.",
                           "input": code["input"], "tests": code["tests"], "expect": code["expect"]})
        call("factory.solve", "denied", spec, alias="no-model")
        with HTTPServer(("127.0.0.1", 0), Provider) as provider:
            Thread(target=provider.serve_forever, daemon=True).start()
            try:
                profile = {"mode": "remote", "model": "fixture", "key_required": False,
                           "endpoint": f"http://127.0.0.1:{provider.server_port}/v1"}
                subprocess.check_output([*binary, "do", "llm.configure", "--text", json.dumps(profile)])
                call("factory.solve", "queued", spec, alias="make-adder")
                report = wait("make-adder", "completed")
                if (report["verified"] is not True or report["attempt"] != 2 or report["solution"] != code["python"]
                        or sum(step["action"] == "sandbox.remove" for step in report["steps"]) != 2
                        or len(prompts) != 2 or prompts[-1]["failed_check"] != "tests_failed"
                        or any("input" in p or "expect" in p for p in prompts)):
                    raise RuntimeError("repair or provider input did not match the contract")
                call("factory.solve", "queued", spec, alias="stop-after-two")
                failed = wait("stop-after-two", "failed")
                if "solution" in failed or len(prompts) != 4 or failed["attempt"] != 2:
                    raise RuntimeError("repair was not bounded")
            finally:
                provider.shutdown()
                subprocess.check_output([*binary, "do", "llm.configure", "--text", '{"mode":"stub"}'])

    def jobs():
        spec = json.dumps({"source": source, "task": "FAIL: test_total\nRan 3 tests in 0.1s\n",
                           "expect": json.dumps({"tests_run": 3, "failures": ["test_total"]})})
        call("factory.submit", "queued", spec, alias="repo-run")
        call("factory.submit", "queued", spec, alias="to-cancel")
        call("factory.cancel", "cancellation_requested", alias="to-cancel")
        call("factory.status", "denied", alias="repo-run", user="observer")
        call("factory.cancel", "denied", alias="repo-run", user="observer")
        if call("factory.jobs", "list", target=False, user="observer"):
            raise RuntimeError("unexpected job disclosure")
        wait("to-cancel", "cancelled")
        result = wait("repo-run", "failed" if options.failing else "completed")
        monitor = json.loads(subprocess.check_output([*binary, "do", "factory.monitor"], text=True))
        row = next(j for j in monitor["jobs"] if j["name"] == "repo-run")
        if (row["caller"] != "builder" or row["backend"] != options.backend
                or row["cleanup"] != "clear" or row["status"] != result["status"]
                or not row["submitted_ms"] <= row["started_ms"] <= row["finished_ms"]
                or not row["steps"] or not all(s["duration_ms"] >= 0 for s in row["steps"])
                or {"output", "solution", "error", "tests"}.intersection(row)):
            raise RuntimeError(f"wrong factory monitor projection: {row}")
        if options.failing:
            if result["stage"] != "factory.test" or "output" in result:
                raise RuntimeError(f"failed tests did not block the task: {result}")
            return
        if result["verified"] is not True or result["cleanup"] != "clear":
            raise RuntimeError(f"unverified job: {result}")
        if call("factory.submit", "completed", spec, alias="repo-run") != result:
            raise RuntimeError("duplicate submission changed the result")
        direct = json.loads(subprocess.check_output(
            [*binary, "do", "factory.submit", "local-agent", "--text", spec], text=True, timeout=360))
        if direct["status"] != "completed" or direct["verified"] is not True or direct["cleanup"] != "clear":
            raise RuntimeError(f"unexpected direct result: {direct}")
        call("factory.status", "denied", alias="local-agent")
        if options.builder != "python":
            return
        code = {"python": "def add(a,b): return a+b\nif __name__ == '__main__': print(add(*map(int,input().split())))",
                "input": "15 27", "tests": "import unittest, worker\nclass Check(unittest.TestCase):\n"
                "    def test_add(self): self.assertEqual(worker.add(2,3),5)", "expect": "42"}
        token_file = root / "agent.token"
        with token_file.open("x") as token:
            token_file.chmod(0o600)
            token.write(tokens["builder"])
        cmd = [os.sys.executable, str(ROOT / "examples/factory/submit.py"), "client-run"]
        env = {**os.environ, "USELESS_OS_URL": "http://" + addr, "USELESS_OS_TOKEN_FILE": str(token_file)}
        sample = {"python": "print(6 * 7)", "expect": "42"}
        collected = json.loads(subprocess.check_output(cmd, input=json.dumps(sample), text=True, env=env, timeout=360))
        if collected["verified"] is not True or collected != json.loads(subprocess.check_output(
                [*cmd, "--resume"], env=env, text=True, timeout=45)):
            raise RuntimeError("example client failed to collect a verified result")
        command = "do sandbox.run via-mind " + json.dumps(code)
        response = request("/a2a", {"jsonrpc": "2.0", "id": 5, "method": "SendMessage",
                                     "params": {"message": {"messageId": uuid.uuid4().hex, "role": "ROLE_USER",
                                                            "parts": [{"text": command}]}}})
        if "error" in response:
            raise RuntimeError(f"resident request failed: {response}")
        accepted = json.loads(response["result"]["task"]["artifacts"][0]["parts"][0]["text"])
        if accepted["status"] != "queued":
            raise RuntimeError(f"resident request failed: {accepted}")
        result = wait("via-mind", "completed")
        if result["verified"] is not True or "tests" not in result or result["cleanup"] != "clear":
            raise RuntimeError(f"wrong resident result: {result}")
        call("sandbox.run", "denied", json.dumps({"python": "print(1)"}), alias="via-mind")
        call("sandbox.run", "queued", json.dumps({"python": "print(6 * 7)", "expect": "41"}), alias="mismatch")
        if wait("mismatch", "failed").get("error") != "output_mismatch":
            raise RuntimeError("expected a failed output check")
        call("sandbox.run", "queued", json.dumps({**code, "tests": code["tests"].replace("3),5", "3),6")}),
             alias="bad-tests")
        blocked = wait("bad-tests", "failed")
        if blocked["stage"] != "test" or "output" in blocked:
            raise RuntimeError(f"Python ran despite failing tests: {blocked}")
        if {job["name"] for job in call("factory.jobs", "list", target=False)} != {
                "mismatch", "via-mind", "repo-run", "to-cancel", "bad-tests", "client-run"}:
            raise RuntimeError("wrong job history")
        generation(code)

    created = installed = False
    try:
        banner = server.stdout.readline().decode().strip()
        if not banner.startswith("web http://127.0.0.1:") or not banner.rsplit(":", 1)[1].isdigit():
            raise RuntimeError("listener failed")
        addr = banner.removeprefix("web http://")
        tools = {item["name"] for item in request("/a2c/tools")["tools"]}
        needed = {"factory.solve", "factory.prepare", "factory.submit", "factory.status", "factory.jobs", "factory.cancel", "sandbox.run",
                  "sandbox.status", "sandbox.create", "factory.build", "factory.test", "factory.install",
                  "factory.plan", "factory.run", "factory.remove", "sandbox.remove"}
        if needed - tools:
            raise RuntimeError(f"missing agent tools: {sorted(needed - tools)}")
        if call("sandbox.status", "connected", target=False)["backend"] != options.backend:
            raise RuntimeError("wrong runtime selected")
        jobs()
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
    parser.add_argument("--backend", choices=("openshell","docker","kata", "gvisor"), default="openshell")
    parser.add_argument("--gateway", help="Registered OpenShell gateway name or local Docker socket path.")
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
