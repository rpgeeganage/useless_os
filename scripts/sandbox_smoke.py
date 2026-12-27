"""Exercise typed sandbox work on a disposable device using an existing local toolchain image."""
import json
import os
from pathlib import Path
import secrets
import shlex
import shutil
import subprocess
import sys
import tempfile
import time
import uuid

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from examples.factory.submit import Device, run
from scripts.language_smoke import arguments, setup, stage, web_service

EXAMPLES = {
    "node": ("function total(a,b){return a+b}; module.exports=total; if(require.main===module) console.log(total(20,22))",
             "const total=require('./worker');require('node:test')('total',()=>require('node:assert').equal(total(1,2),3))"),
    "rust": ('fn total(a:i32,b:i32)->i32{a+b} fn main(){println!("{}",total(20,22))}',
             'include!("worker.rs"); #[test] fn test_total(){assert_eq!(total(1,2),3)}'),
    "go": ('package main\nimport "fmt"\nfunc total(a,b int) int {return a+b}\nfunc main(){fmt.Println(total(20,22))}',
           'package main\nimport "testing"\nfunc TestTotal(t *testing.T){if total(1,2)!=3 {t.Fatal("incorrect")}}'),
}


def good(result):
    assert result['status'] == 'completed' and result['cleanup'] == 'clear' and result['verified'] is True, result
    return result


def validate(root, options):
    binary, factory = setup(root, options, "example")
    config = factory / "runtime.json"
    settings = json.loads(config.read_text())
    def direct(*args):
        return json.loads(subprocess.check_output([*binary, 'do', *args], timeout=290))
    gate = direct("factory.onboard", "sandbox", "--text", '{"language":"node"}')
    assert not gate["ready"] and "inline_language_disabled" in gate["blocked"], gate
    settings.update(inline_languages=list(EXAMPLES), inline_python=True, sessions=True)
    config.write_text(json.dumps(settings))
    project = root / "library"
    project.mkdir()
    (project / "test_total.py").write_text("import unittest\nclass Total(unittest.TestCase):\n def test_sum(self): self.assertEqual(2+2,4)\n")
    # Keep the worker convention and ordinary Node discovery in the same
    # project. Require evidence from both in the successful standalone run.
    node = project / "node"
    node.mkdir()
    (node / "test_worker.js").write_text("require('node:test')('worker-case',()=>{})")
    (node / "library.test.js").write_text("require('node:test')('library-case',()=>{})")
    revision = stage(project, factory, "example")
    enrolled = subprocess.check_output(
        [*binary, 'enroll', 'builder', 'observer'], text=True,
        env={**os.environ, 'USELESS_AUTH_PASSPHRASE': secrets.token_hex(24)})
    tokens = dict(line.split(':', 1) for line in enrolled.splitlines()
                  if line.startswith(('builder:', 'observer:')))
    # Simulate losing one provisioning reply after the real engine created
    # the box. Only this isolated service gets the temporary CLI wrapper.
    docker = shutil.which("docker")
    assert docker and Path(docker).is_absolute()
    wrapper = root / "docker"
    marker = shlex.quote(str(root / "lost-once"))
    wrapper.write_text(f"""#!/bin/sh
if [ "$3" = run ] && [ ! -e {marker} ]; then
    {shlex.quote(docker)} "$@" > {marker} || exit 2
    exit 1
fi
exec {shlex.quote(docker)} "$@"
""")
    wrapper.chmod(0o700)
    service = ["/usr/bin/env", "PATH=" + str(root) + os.pathsep + os.environ["PATH"], *binary]
    with web_service(service) as origin:
        client = Device(origin, tokens["builder"])
        observer = Device(origin, tokens["observer"])
        auto = dict(python="print(21*2)", expect="42", candidates=["microvm","container"])
        chosen = good(run(client,"automatic",auto,150))
        assert chosen["backend"] == "docker" and chosen["isolation"] == "container"
        steps = [s["action"] for s in chosen["steps"]]
        assert chosen["provision_retries"] == 1 and steps.count("run") == 1, chosen
        assert steps[:3] == ["sandbox.create", "sandbox.remove", "sandbox.create"], steps
        lost = (root / "lost-once").read_text().strip()
        assert lost and lost not in subprocess.check_output(
            [docker, "container", "ls", "--all", "--no-trunc", "--format", "{{.ID}}"], text=True).splitlines()
        print("Lost provisioning reply reconciled before one retry and one worker run", flush=True)
        for blocked in [dict(auto, min_ram_mib=10**9), dict(auto,candidates=["microvm"])]:
            try:
                run(client, "blocked",blocked,60)
            except RuntimeError as err:
                assert "task blocked" in str(err), err
            else:
                raise AssertionError("ineligible candidate submitted")
        assert len(client.call("factory.jobs")["jobs"]) == 1
        print("Selection pinned, stricter requests and over-budget jobs stopped",flush=True)
        open_job = dict(python="open('shared.txt','w').write('42');print('stored')", expect="stored",
                        session={"ttl_seconds": 120, "max_runs": 2}, isolation="container")
        opened = run(client, "open", open_job, 100)
        assert opened["cleanup"] == "retained" and opened["session"]["remaining"] == 1, opened
        followup = dict(python="print(open('shared.txt').read())", expect="42",
                        session={"id": opened["session"]["id"]}, isolation="container")
        foreign = run(observer, "other", followup, 100)
        assert foreign["status"] == "failed" and foreign["cleanup"] == "clear", foreign
        assert good(run(client, "finish", followup, 100))["output"].strip() == "42"
        assert client.call('factory.status', target='open')['cleanup'] == "clear"
        assert run(client, "exhausted", followup, 100)["status"] == "failed"
        print("Session reuse, caller separation and budget cleanup passed", flush=True)
        retained = run(client, "early", open_job, 100)
        assert retained["cleanup"] == "retained"
        assert client.call("factory.cancel", target="early", text="session")["cleanup"] == "clear"
        open_job["session"]["ttl_seconds"] = 18
        expired = run(client, "short", open_job, 100)
        assert expired["cleanup"] == "retained", expired
        for language, (code, tests) in EXAMPLES.items():
            job = dict(language=language, code=code, tests=tests, expect="42", isolation="container")
            result = good(run(client, "check-"+language, job, 240))
            assert result["output"].strip() == "42" and result["language"] == language
            assert any(s["action"] == "test" for s in result["steps"])
            print(language, "tested, verified and cleaned", flush=True)
        # Submit an explicit turn to the resident agent and reconnect over A2C.
        code, tests = EXAMPLES["node"]
        command = "do sandbox.run resident " + json.dumps(
            dict(language="node", code=code, tests=tests, isolation="container", expect="42"))
        response = client.request("/a2a", {"jsonrpc": "2.0", "id": 5, "method": "SendMessage",
                                           "params": {"message": {"messageId": uuid.uuid4().hex, "role": "ROLE_USER",
                                                                  "parts": [{"text": command}]}}})
        accepted = json.loads(response["result"]["task"]["artifacts"][0]["parts"][0]["text"])
        assert accepted["status"] == "queued"
        good(run(client, "resident", None, 120))
        print("Resident agent ran supplied Node tests and paired caller reconnected", flush=True)
        request = dict(source=dict(repo="local:example", revision=revision, build="python"),
                       test_only=True, isolation="container")
        report = good(run(client, "library-tests", request, 160))
        assert report["test_only"] and report["output"] == "passed"
        assert not {"factory.install", "factory.run", "factory.remove"} & {s["action"] for s in report["steps"]}
        print("Library tested without a worker or install", flush=True)
        request["source"].update(build="node", subdir="node")
        suite = good(run(client, "node-suites", request, 160))
        assert "worker-case" in suite["tests"] and "library-case" in suite["tests"], suite
        print("Standalone Node worker and library tests both executed", flush=True)
        failure = run(client, "invalid", dict(language="node", code="console.log(42)", tests="throw Error('failed')"), 120)
        assert not failure.get("provision_retries")
        assert failure["status"] == "failed" and failure["cleanup"] == "clear"
        assert all(s["action"] != "run" for s in failure["steps"])
        assert len(observer.call("factory.jobs")["jobs"]) == 1
        time.sleep(max(0, expired["session"]["expires_ms"] / 1000 - time.time() + 1))
        followup["session"] = {"id": expired["session"]["id"]}
        assert run(client, "expired", followup, 100)["status"] == "failed"
        assert client.call('factory.status', target='short')['cleanup'] == 'clear'
        print("Explicit close and expiry passed",flush=True)
        runtime=client.call("factory.jobs")["analytics"]["runtimes"]["docker"]
        gauges=client.call("factory.metrics")["gauges"]
        assert runtime["execution_ms"]["p95"] == gauges["sandbox_docker_execution_ms_p95"]
        for key in ["cpu_usec","memory_peak_bytes"]:
            if runtime[key] is None:
                assert f"sandbox_docker_{key}_p95" not in gauges
            else:
                assert runtime[key]["p95"] == gauges[f"sandbox_docker_{key}_p95"] > 0
        print("Runtime history and numeric gauges agree",runtime,flush=True)


if __name__ == "__main__":
    options = arguments().parse_args()
    if options.backend != "docker" or not __debug__:
        raise SystemExit("Use the local Docker toolchain image with assertions enabled")
    with tempfile.TemporaryDirectory() as folder:
        validate(Path(folder), options)
