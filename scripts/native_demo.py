#!/usr/bin/env python3
"""Demonstrate agent-native checks offline with disposable paired profiles and a fixture engine."""
import json
import os
from pathlib import Path
import secrets
import shutil
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from examples.factory import native, submit  # noqa: E402
from scripts import agent_setup, verification_smoke as smoke  # noqa: E402

REFERENCE = {"verification": "change-17", "version": "v3", "isolation": "container"}
PUBLIC = ("verification", "status", "verified", "cleanup")


def compact(value):
    return json.dumps(value, separators=(",", ":"))


def require(condition, reason):
    if not condition:
        raise RuntimeError(reason)


def demo():
    root = Path(tempfile.mkdtemp(prefix="uos-demo-", dir="/tmp")).resolve()
    home, client = root / "device", root / "client"
    factory = home / "factory"
    saved = dict(os.environ)
    engine = server = None
    try:
        client.mkdir(mode=0o700)
        shutil.copytree(ROOT / "trusted", root / "trusted")
        binary = smoke.binary()
        cli = lambda *args, **kw: smoke.device(binary, home, *args, **kw)
        resident = lambda action, target=None, body=None: json.loads(cli(
            "do", action, *([target] if target else []), *(["--text", compact(body)] if body else [])))
        cli("init")
        cli("boot")
        smoke.ensure_fixture_docker(root / "tools")
        engine = smoke.Engine(root / "engine.sock")
        base, good = smoke.archive("BASE"), smoke.archive("GOOD")
        smoke.prepare(home, str(engine.sock), {smoke.BASE: base, smoke.GOOD: good})
        cli("enroll", env={**os.environ, "USELESS_AUTH_PASSPHRASE": secrets.token_hex(24)})
        server = subprocess.Popen(
            [str(binary), "--home", str(home), "--trusted", str(root / "trusted"), "web", "--listen", "127.0.0.1:0"],
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, cwd=ROOT)
        url = next(line.strip().removeprefix("web ") for line in server.stdout if line.startswith("web http://"))

        def pair(profile):
            env = {"HOME": str(client), "PATH": "/usr/bin:/bin"}
            connect = lambda: json.loads(subprocess.run(
                [sys.executable, "-B", "scripts/agent_setup.py", "connect", "--profile", profile, "--url", url],
                cwd=ROOT, env=env, capture_output=True, text=True, timeout=120).stdout)
            ticket = connect()
            require(ticket["status"] == "needs_approval", "pairing_ticket")
            cli(*ticket["operator_args"].split())
            require(connect()["ready_for_work"], "pairing_failed")

        pair("scout")
        pair("other")
        records = json.loads((home / "secrets/callers.json").read_text())
        records = records.get("accounts", records)
        scout = records["scout"]["id"]

        def write(relative, value):
            path = factory / relative
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(json.dumps(value))
            path.chmod(0o600)

        spec = factory / "verification/change-17.json"
        smoke.write_spec(spec, base, good, smoke.GOOD)
        write("verification/change-17.json", {**json.loads(spec.read_text()), "allowed_callers": ["operator", scout]})
        write("native/restore-rehearsal/demo.json",
              {"roles": {"rehearser": ["operator", scout]}, "data": {"scenario": "restore"}})

        os.environ["HOME"] = str(client)
        for key in ("USELESS_OS_TOKEN_FILE", "USELESS_OS_URL"):
            os.environ.pop(key, None)

        def profile(name):
            os.environ["USELESS_OS_PROFILE"] = name
            return submit.Device.from_env()

        jobs = lambda: sorted(p.name for p in (factory / "installed").glob("*/jobs/*.json"))
        device = profile("scout")
        catalog = device.call("factory.discover")
        require(catalog["verification"]["task"] == "private-check", "discovery")
        require(catalog["workflows"] == ["restore-rehearsal"], "workflow_discovery")
        ready = submit.verification_preflight(device, REFERENCE)
        require(ready["ready"], "preflight")
        require(native.ready(device, "restore-rehearsal", "demo")["ready"], "workflow_ready")
        require(jobs() == [], "read_only_submitted")
        local_ready = resident("factory.onboard", "private-check", REFERENCE)
        require(local_ready == device.call("factory.onboard", target="private-check", text=compact(REFERENCE)),
                "readiness_mismatch")

        sent = []
        original = device.call

        def lose(action, **args):
            sent.append(action)
            reply = original(action, **args)
            if action == "factory.submit":
                raise ConnectionResetError("lost reply")
            return reply

        device.call = lose
        submit.run(device, "demo-check", REFERENCE, 60)
        paired = submit.verification_resume(profile("scout"), "demo-check", REFERENCE, 60)
        require(sent.count("factory.submit") == 1 and jobs() == ["demo-check.json"], "duplicate_submission")
        require(submit.completion(paired, 60) == ("completed", 0), "paired_check")

        other = profile("other")
        require("verification" not in other.call("factory.discover"), "other_discovery")
        for action, target, body in (("factory.submit", "other-check", REFERENCE),
                                     ("factory.status", "demo-check", REFERENCE),
                                     ("factory.onboard", "restore-rehearsal", {"ref": "demo"})):
            try:
                other.call(action, target=target, text=compact(body))
            except RuntimeError:
                continue
            raise RuntimeError("other_caller_allowed")
        require(jobs() == ["demo-check.json"], "denied_submission")

        resident("factory.submit", "local-check", REFERENCE)
        deadline = time.monotonic() + 60
        while True:
            local = resident("factory.status", "local-check", REFERENCE)
            if local["status"] not in ("queued", "running") or time.monotonic() > deadline:
                break
            time.sleep(0.2)
        view = {key: paired[key] for key in PUBLIC}
        require(view == {key: local[key] for key in PUBLIC}, "result_mismatch")

        rehearsal = native.write(profile("scout"), "restore-rehearsal", "demo", "demo-1", "run")["result"]
        require(native.read(profile("scout"), "restore-rehearsal", "demo", "demo-1", "resume")["result"] == rehearsal,
                "workflow_resume")
        local_rehearsal = resident("factory.objective", "demo-1",
                                   {"workflow": "restore-rehearsal", "ref": "demo", "op": "run"})["result"]
        require(rehearsal == local_rehearsal and rehearsal["state"] == "restored", "workflow_mismatch")
        require(not json.loads(cli("do", "factory.monitor"))["environments"], "cleanup")
        return {"simulated_engine": True, "profiles": 2, "read_only_submissions": 0,
                "paired_submissions": 1, "reconnected": True, "second_caller_denied": True,
                "result": view, "resident_matches": True, "rehearsal": rehearsal["state"]}
    finally:
        if server:
            server.kill()
            server.wait(timeout=10)
            server.stdout.close()
        if engine:
            engine.close()
        smoke.stop_owner(home)
        os.environ.clear()
        os.environ.update(saved)
        shutil.rmtree(root, ignore_errors=True)


if __name__ == "__main__":
    try:
        print(json.dumps(demo()))
    except (RuntimeError, agent_setup.SetupError, subprocess.CalledProcessError, KeyError, StopIteration) as error:
        print(json.dumps({"error": type(error).__name__, "detail": str(error)[:120]}), file=sys.stderr)
        sys.exit(1)
