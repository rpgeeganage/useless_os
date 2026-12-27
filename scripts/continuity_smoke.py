"""Local release evolution test. No remote services, secrets or public writes."""
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
import time

from language_smoke import arguments, setup, stage, web_service


def put(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, indent=2) + "\n")


def exercise(root, options):
    binary, factory = setup(root, options, "sample")
    directory = factory / "installed/operator"
    program = factory / "programs/sample.json"
    pipeline = factory / "pipelines/sample/factory.yaml"

    def call(action, name=None, data=None):
        args = [*binary, "do", "factory." + action]
        if name:
            args.append(name)
        if data is not None:
            args.extend(["--text", data if isinstance(data, str) else json.dumps(data)])
        value = json.loads(subprocess.check_output(args, timeout=420))
        return value

    def release(name, files, deploy=True):
        return call("objective", name, {"program": "sample", "goal": "Update worker",
                                       "files": {"sample": files}, "deploy": deploy})

    def run(name, op="invoke", **args):
        if op == "invoke":
            args = {"pipeline": "sample", "input": "read", **args}
        return call("rollout", name, {"program": "sample", "op": op, **args})

    def revision(tag):
        tree = root / tag
        tree.mkdir()
        (tree / "worker.py").write_text("print('initial')\n")
        (tree / "marker.txt").write_text(tag)
        (tree / "test_worker.py").write_text(
            "import unittest, time\nfrom pathlib import Path\nclass T(unittest.TestCase):\n"
            " def test_worker(self):\n  if Path('pause.txt').exists(): time.sleep(12)\n"
            "  self.assertTrue(Path('worker.py').is_file())\n")
        (tree / "SKILL.md").write_text("---\nname: sample\ndescription: Read a number\n---\nReturn a number.\n")
        if tag == "alpha":
            rev = stage(tree, factory, "sample")
        else:
            rev = stage(tree, factory, tag)
            (factory / f"sources/{tag}/{rev}.tar.gz").rename(factory / f"sources/sample/{rev}.tar.gz")
        archive = factory / f"sources/sample/{rev}.tar.gz"
        source = {"repo": "local:sample", "revision": rev, "backend": "docker", "build": "python",
                  "archive_sha256": hashlib.sha256(archive.read_bytes()).hexdigest()}
        put(pipeline, {"apiVersion": "useless.os/v1alpha1", "kind": "SoftwareFactory",
                       "spec": {"source": source, "editable": ["worker.py", "marker.txt", "pause.txt"],
                                "holdouts": [{"input": "test", "expect": "42"}]}})
        return archive

    code = "import sys\nfrom pathlib import Path\ns=sys.stdin.read().strip()\nprint(Path('marker.txt').read_text() if s=='read' else 42)\n"
    config = {"pipelines": ["sample"], "continuous": True, "isolation": "container",
              "health": {"sample": {"input": "health", "expect": "42"}}}
    put(program, config)
    archive = revision("alpha")
    info = call("negotiate", "sample")
    pin = info["pipelines"]["sample"]["workflow_sha256"]
    intake = call("prepare", "survey", {"repo":"local:sample","revision":archive.name.split(".")[0],"isolation":"container"})
    plan = intake["preparation"]
    assert plan["skill"]["name"] == "sample" and plan["onboarding"]["matches"][0]["program_sha256"] == info["program_sha256"]
    maintenance = {**config,"intervalSeconds":120, "maintenance":[{"kind":"cleanup","goal":"Update the code"}]}
    put(program,maintenance)
    assert call("schedule","sample","start")["enabled"]
    put(program,{**maintenance,"intervalSeconds":180})
    suspended=call("schedule","sample","status")
    assert suspended["reason"]=="schedule_changed" and suspended["blocked"] and not suspended["enabled"]
    assert call("schedule","sample","start")["enabled"]
    call("schedule","sample","stop")
    put(program,{**config,"limits":{"dailyObjectives":0}})
    preview=call("negotiate","sample",{"goal":"Update worker","deploy":True,"files":{"sample":{"worker.py":code}}})
    assert not preview["ready"] and "program_budget_exhausted" in preview["blocked"],preview
    assert not (directory/"budgets/sample.json").exists()
    refusal=release("refuse",{"worker.py":code})
    assert refusal["reason"]=="program_budget_exhausted" and not refusal["timeline"]
    put(program,{**config,"limits":{"maxMemoryMib":256}})
    assert "resource_limit" in call("negotiate","sample")["blocked"]
    config["limits"]={"dailyObjectives":12,"dailyCalls":0,"dailyCostMicros":0,"maxSnapshotMib":4,"snapshotRetentionDays":1}
    put(program,config)
    print("Intake, blocked schedule, reauthorization and budget refusal passed",flush=True)
    first = release("first", {"worker.py": code})
    assert first["status"] == "completed", first
    assert release("proposal", {"marker.txt": "discarded"}, False)["status"] == "completed"
    second = release("second", {"marker.txt": "kept"})
    assert second["status"] == "completed", second
    assert run("read-second")["output"].strip() == "kept"
    job = second["changes"]["sample"]
    assert call("status", job)["baseline"] == first["changes"]["sample"]
    assert call("artifacts", job, "files") == {"worker.py": code, "marker.txt": "kept"}
    print("Accepted baseline inherited, unused proposal excluded", flush=True)
    if info["resources"]["parallel_jobs"] >= 2:
        with ThreadPoolExecutor() as pool:
            slow = pool.submit(release, "concurrent", {"pause.txt": "slow"})
            for _ in range(180):
                time.sleep(0.25)
                if slow.done():
                    raise AssertionError(slow.result())
                record = call("progress", "concurrent")
                step = record["timeline"].get("verify-sample")
                if step and call("status", step["job"])["stage"] == "test":
                    break
            else:
                raise AssertionError("test stage never started")
            assert run("during-build")["output"].strip() == "kept"
            assert not slow.done()
            assert run("switch", "rollback")["status"] == "completed"
            stale = slow.result()
            assert stale["reason"] == "release_changed", stale
            print("Served active release during build and rejected stale promotion", flush=True)
    else:
        assert run("switch", "rollback")["status"] == "completed"
        print("Single worker device, concurrent case skipped", flush=True)
    snapshot = directory / "snapshots/sample" / hashlib.sha256(archive.read_bytes()).hexdigest()
    revision("beta")
    archive.unlink()
    assert run("not-approved")["reason"] == "workflow_changed"
    config["approvedHistory"] = {"sample": [pin]}
    put(program, config)
    assert run("authorized")["output"].strip() == "alpha"
    config["reconcileUpstream"]=True
    put(program,config)
    merged=release("reconcile", {"pause.txt": "accepted"},False)
    assert merged["status"]=="completed",merged
    assert call("artifacts",merged["changes"]["sample"],"files")["worker.py"]==code
    config.pop("reconcileUpstream")
    put(program,config)
    assert release("next", {"worker.py": code})["status"] == "completed"
    assert run("read-beta")["output"].strip() == "beta"
    assert run("restore", "rollback")["status"] == "completed"
    assert run("read-alpha")["output"].strip() == "alpha"
    assert call("schedule","sample","prune")["removed"]==0
    original = snapshot.read_bytes()
    snapshot.write_bytes(b"changed")
    assert run("reject-tamper")["reason"] == "snapshot_changed"
    assert not call("monitor")["environments"]
    print("Cross-revision rollback from private snapshot, revocation and tamper checks passed", flush=True)
    snapshot.write_bytes(original)
    config.update(rollout=[50,100],probeSeconds=3600,
                  canary={"minSamples":2,"soakSeconds":1,"maxFailurePercent":0},
                  repair={"goal":"Prevent failures","files":{"sample":{"worker.py":code,"marker.txt":"repaired"}}})
    put(program,config)
    broken = code.replace("print(", "if s=='boom': raise SystemExit(1)\nprint(")
    candidate=release("candidate",{"worker.py":broken})
    assert candidate.get("release",{}).get("percent")==50,candidate
    hold=run("wait-for-samples","advance")["release"]
    assert hold["traffic"]["decision"]=="collecting" and hold["percent"]==50
    keys=iter(f"test-{j}" for j in range(100) if int.from_bytes(hashlib.sha256(f"test-{j}".encode()).digest()[:2],"big")%100<50)
    assert run(next(keys))["output"].strip()=="beta"
    assert run(next(keys),input="boom")["status"]=="failed"
    failed=run("evaluate","advance")
    assert failed["reason"]=="canary_degraded" and failed["release"]["health"]=="rolled_back",failed
    incident=failed["release"]["incidents"][0]
    assert incident["status"]=="pending"
    with web_service(binary):
        for _ in range(160):
            time.sleep(1)
            event=call("progress")["releases"]["sample"]["incidents"][0]
            if event["status"]!="pending":
                break
        assert event["status"]=="validating",event
        assert call("progress",incident["repair"])["status"]=="completed"
    for _ in range(2):
        assert run(next(keys))["output"].strip()=="repaired"
    fixed=run("verify-repair","advance")
    assert fixed["release"]["incidents"][0]["status"]=="repaired",fixed
    assert run("restored")["output"].strip()=="repaired"
    assert not call("monitor")["environments"]
    print("Traffic gate, rollback, automatic repair and verified promotion passed",flush=True)


if __name__ == "__main__":
    parser = arguments()
    opts = parser.parse_args()
    if opts.backend != "docker":
        parser.error("This test only uses a local offline container image")
    with tempfile.TemporaryDirectory(prefix="factory-continuity-") as scratch:
        exercise(Path(scratch), opts)
