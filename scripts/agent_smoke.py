"""Create, deploy, suspend and recover a new application on a disposable device."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from language_smoke import arguments, setup, ROOT, web_service

sys.path.insert(0, str(ROOT))
from examples.factory import application, provision


def exercise(root, options):
    command, factory = setup(root, options, "inventory")
    device = provision.Local(factory.parent, options.binary)
    name = "inventory"
    rule = {"environment": "testing", "isolation": "container", "starter": "api", "allowRestore": True,
            "useMemory": True, "recoverySeconds": 3600}
    provision.install(factory, {"intake/inventory.json": provision.encode(rule)})
    request = {"objective": "Build an inventory counter API", "environment": "testing"}
    enrolled = provision.intake(device, factory, name, request)
    assert enrolled["ready"], enrolled
    request.update(name="create-inventory", isolation="container", starter=True, deploy=True,
                   program_sha256=enrolled["program_sha256"])
    plan = application.operate(device, "plan", name, request)
    assert plan["ready"] and plan["simulation"] and plan["consumers"][name][0]["program"] == name, plan
    print("Policy, project creation, preparation and simulation passed", flush=True)
    created = application.operate(device, "create", name, request)
    assert created["outcome"] == "completed", created
    watch = device.call("factory.progress", target=request["name"], text='{"wait_seconds":1}')
    assert watch["event"] == "completed" and "output" not in watch and "timeline" not in watch
    docs = device.call("factory.progress", target=request["name"], text="documentation")
    assert docs["active"] and "GET /total" in docs["markdown"]
    memory = device.call("factory.memory", target=name, text='{"program":true}')
    assert memory["pipelines"][name][0]["result"] == "completed"
    metrics = application.operate(device, "targets", name, {"minutes": 1, "history": ["objectives_accepted"],
        "targets": {"objectives_accepted_percent": {"minutes": 1, "min": 100, "passPercent": 100}}})
    assert metrics["ready"] and metrics["history"]["objectives_accepted"] == [1]
    print("Verified objective, completion event, generated docs, memory and SLO passed", flush=True)

    # Simulate the controller losing the final journal write of a completed
    # child. On restart the parent must reuse the original signed child job.
    state = factory / "installed/operator"
    body = dict(application.objective(name, request), deploy=False)
    body["files"][name]["worker.py"] += "\n# Check totals after an interruption.\n"
    proposal = device.call("factory.objective", target="resume-test", text=json.dumps(body))
    assert proposal["status"] == "completed", proposal
    journal = state / "operations/resume-test.json"
    waiting = json.loads(journal.read_bytes())
    expected = waiting.pop("changes")
    waiting.update(status="running", finished_ms=None, request=body)
    waiting["timeline"]["verify-inventory"]["status"] = "started"
    jobs = set((state / "jobs").glob("*.json"))
    journal.write_text(json.dumps(waiting))
    (state / "pending/resume-test.json").write_text("true")
    with web_service(command):
        for _ in range(60):
            resumed = device.call("factory.progress", target="resume-test")
            if resumed.get("finished_ms"):
                break
            time.sleep(.5)
    assert resumed["status"] == "completed" and resumed["changes"] == expected, resumed
    assert all(resumed["timeline"][s["id"]]["status"] == "completed" for s in resumed["plan"]["steps"])
    assert set((state / "jobs").glob("*.json")) == jobs
    print("Restart resumed the saved plan without duplicating a verified child", flush=True)

    def service(job, op, **details):
        return application.operate(device, "operate", name, dict(request, name=job, operation=dict(op=op, **details)))

    assert service("start-app", "service-start")["service"]["status"] == "active"
    api = {"path": "/total", "method": "POST", "key": "products", "body": 3}
    assert service("increment", "request", api=api)["output"] == {"total": 3}
    assert service("increment", "request", api=api)["output"] == {"total": 3}
    application.operate(device, "configure", name, dict(request, schedule="start"))
    with web_service(command):
        for _ in range(60):
            schedule = json.loads((state / "schedules/inventory.json").read_bytes())
            if schedule.get("last_status") in ("completed", "failed"):
                break
            time.sleep(1)
    assert schedule["last_status"] == "completed", schedule
    check = service("check-backup", "service-verify", backup={"slot": 1})
    assert check["service"]["backup"]["restore_drill"] == "passed"
    package = root / "inventory.package"
    meta = json.loads(subprocess.check_output([*command, "application", "export", name, str(package), "--slot", "1"]))
    destination = root / "other"
    destination.mkdir()
    cmd, other = setup(destination, options, name)
    target = provision.Local(other.parent, options.binary)
    provision.install(other, {"intake/inventory.json": provision.encode(rule)})
    provision.intake(target, other, name, {"environment": "testing", "objective": request["objective"]})
    receive = [*cmd, "application", "import", name, str(package), "--slot", "2", "--trust", meta["sender"], "--sha256"]
    assert subprocess.run([*receive, "0"*64], capture_output=True).returncode != 0
    payload = json.loads(subprocess.check_output([*receive, meta["sha256"]]))
    assert payload["active"] is False and payload["backup"]["records"] == 1
    proposal = dict(payload["proposal"], deploy=True)
    verified = target.call("factory.objective", target="destination", text=json.dumps(proposal))
    assert verified["status"] == "completed", verified
    def destination_op(job, op, **details):
        return target.call("factory.rollout", target=job, text=json.dumps(dict(program=name, op=op, **details)))
    restored = destination_op("restore", "service-restore", backup={"slot": 2, "sha256": payload["backup"]["sha256"]})
    assert restored["status"] == "completed", restored
    assert destination_op("activate", "service-start")["status"] == "completed"
    assert destination_op("confirm", "request", api=dict(api, method="GET", body=None))["output"] == {"total": 3}
    print("Second home rejected the wrong digest, verified, rebuilt and restored the package", flush=True)

    job = dict(application.objective(name, request), goal="Keep this release unchanged")
    with subprocess.Popen([*command, "do", "factory.objective", "halt", "--text", json.dumps(job)],
                          stdout=subprocess.PIPE, text=True) as process:
        for _ in range(300):
            path = state / "operations/halt.json"
            if path.is_file() and json.loads(path.read_bytes()).get("timeline"):
                break
            time.sleep(.05)
        cancelled = device.call("factory.cancel", target="halt", text="objective")
        assert cancelled["status"] == "cancellation_requested", cancelled
        process.communicate(timeout=120)
    with web_service(command):
        for _ in range(60):
            result = device.call("factory.progress", target="halt")
            if result.get("finished_ms"):
                break
            time.sleep(.5)
    assert result["status"] == "cancelled", result
    assert json.loads((state/"releases/inventory.json").read_bytes())["last_operation"] == "create-inventory"
    assert not device.call("factory.monitor")["environments"]
    print("Objective cancelled across active child and pending release with clean sandbox", flush=True)
    for verb in ("suspend", "resume", "suspend", "retire"):
        result = application.operate(device, verb, name, request)
        assert application.inspect(device, name, request)["ready"] == (verb == "resume"), result
    try:
        service("retired", "request", api=api)
    except ValueError:
        pass
    else:
        raise AssertionError("retired application accepted traffic")
    print("Scheduled isolated restore drill, suspend, resume, retirement and denied write passed", flush=True)


if __name__ == "__main__":
    args = arguments().parse_args()
    if args.backend != "docker":
        raise SystemExit("local Docker only")
    with tempfile.TemporaryDirectory(prefix="agent-factory-") as path:
        exercise(Path(path), args)
