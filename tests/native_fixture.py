"""Disposable enrolled device for agent-native workflow tests. Only the engine is simulated."""
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
import unittest

from examples.factory import submit

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location("native_smoke", ROOT / "scripts/verification_smoke.py")
smoke = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(smoke)

REFERENCE = {"verification": "change-17", "version": "v3", "isolation": "container"}


def compact(value):
    return json.dumps(value, separators=(",", ":"))


class NativeCase(unittest.TestCase):
    callers = ("alice", "bob")

    def setUp(self):
        self.root = Path(tempfile.mkdtemp(prefix="uos-n-", dir="/tmp"))
        self.home = self.root / "device"
        self.factory = self.home / "factory"
        self.search = os.environ.get("PATH", "")
        self.server = None
        self.engine = None
        self.addCleanup(self.teardown)
        shutil.copytree(ROOT / "trusted", self.root / "trusted")
        self.binary = smoke.binary()
        smoke.verifier()
        self.cli("init")
        self.cli("boot")
        smoke.ensure_fixture_docker(self.root / "tools")
        self.engine = smoke.Engine(self.root / "engine.sock")
        self.base, self.good = smoke.archive("BASE"), smoke.archive("GOOD")
        smoke.prepare(self.home, str(self.engine.sock), {smoke.BASE: self.base, smoke.GOOD: self.good})
        issued = self.cli("enroll", *self.callers, env={**os.environ, "USELESS_AUTH_PASSPHRASE": "fixture-pass"})
        self.tokens = dict(line.split(":", 1) for line in issued.splitlines()[1:])
        records = json.loads((self.home / "secrets/callers.json").read_text())
        records = records.get("accounts", records)
        self.ids = {name: records[name]["id"] for name in self.callers}
        spec = self.factory / "verification/change-17.json"
        smoke.write_spec(spec, self.base, self.good, smoke.GOOD)
        body = json.loads(spec.read_text())
        body["allowed_callers"] = ["operator", self.ids["alice"]]
        self.write("verification/change-17.json", body)
        self.start()

    def teardown(self):
        self.stop()
        if self.engine:
            self.engine.close()
        smoke.stop_owner(self.home)
        os.environ["PATH"] = self.search
        shutil.rmtree(self.root, ignore_errors=True)

    def cli(self, *args, **kwargs):
        return smoke.device(self.binary, self.home, *args, **kwargs)

    def start(self):
        self.server = subprocess.Popen(
            [str(self.binary), "--home", str(self.home), "--trusted", str(self.root / "trusted"),
             "web", "--listen", "127.0.0.1:0"],
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, cwd=ROOT)
        for line in self.server.stdout:
            if line.startswith("web http://127.0.0.1:"):
                self.url = line.strip().removeprefix("web ")
                return
        raise RuntimeError("device did not start")

    def stop(self):
        if self.server:
            self.server.kill()
            self.server.wait(timeout=10)
            self.server.stdout.close()
            self.server = None

    def restart(self):
        self.stop()
        smoke.stop_owner(self.home)
        self.cli("boot")
        self.start()

    def write(self, relative, value):
        data = value if isinstance(value, bytes) else json.dumps(value).encode()
        path = self.factory / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
        path.chmod(0o600)

    def paired(self, name="alice"):
        return submit.Device(self.url, self.tokens[name])

    def resident(self, action, target=None, text=None):
        args = ["do", action] + ([target] if target else [])
        if text is not None:
            args += ["--text", text if isinstance(text, str) else compact(text)]
        try:
            return json.loads(self.cli(*args))
        except subprocess.CalledProcessError as error:
            raise RuntimeError(error.stderr.strip()) from None

    def wait(self, read):
        deadline = time.monotonic() + 60
        while True:
            report = read()
            if report.get("status") not in ("queued", "running") or time.monotonic() > deadline:
                return report
            time.sleep(0.2)

    def record(self, workflow, ref, roles, data):
        members = {role: [self.ids.get(name, name) for name in names] for role, names in roles.items()}
        self.write(f"native/{workflow}/{ref}.json", {"roles": members, "data": data})

    def local(self, workflow, ref, operation, op, given=None, write=False):
        body = {"workflow": workflow, "ref": ref, "op": op}
        if given:
            body["input"] = given
        action = "factory.objective" if write else "factory.progress"
        return self.resident(action, operation, body)["result"]

    def remote(self, who, workflow, ref, operation, op, given=None, write=False):
        from examples.factory import native
        call = native.write if write else native.read
        return call(self.paired(who), workflow, ref, operation, op, given)["result"]

    def discovered(self, workflow, ref):
        from examples.factory import native
        alice = self.paired()
        self.assertIn(workflow, alice.call("factory.discover")["workflows"])
        self.assertIn(workflow, self.resident("factory.discover")["workflows"])
        ready = native.ready(alice, workflow, ref)
        self.assertTrue(ready["ready"], ready)
        local = self.resident("factory.onboard", workflow, {"ref": ref})
        self.assertEqual({**local, "roles": ready["roles"]}, ready)

    def program(self, name="app", repo="local:local-app", builder=True, **extra):
        runtime = json.loads((self.factory / "runtime.json").read_text())
        if repo not in runtime["repositories"]:
            runtime["repositories"].append(repo)
            self.write("runtime.json", runtime)
        source = {"repo": repo, "backend": "docker", "revision": smoke.BASE, "build": "python",
                  "archive_sha256": smoke.digest(self.base)}
        case = {"input": "2 3", "expect": "50"}
        spec = {"source": source, "editable": ["app.py"], "holdouts": [case]}
        if builder:
            spec["agents"] = {"builder": "resident"}
        self.write(f"pipelines/{name}/factory.yaml",
                   {"apiVersion": "useless.os/v1alpha1", "kind": "SoftwareFactory", "spec": spec})
        self.write(f"programs/{name}.json", {"isolation": "container", "pipelines": [name],
                                             "health": {name: case}, **extra})
        return name
