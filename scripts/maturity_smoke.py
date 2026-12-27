"""Exercise all four templates and real schedule ticks on a disposable Docker device."""
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import zipfile

from continuity_smoke import put
from language_smoke import ROOT, arguments, setup, stage, web_service

sys.path.insert(0, str(ROOT))
from examples.factory import scaffold, provision


def load(path):
    return json.loads(path.read_text())


def wheels(factory):
    path = factory / "runtime.json"
    cache = {}
    folder = factory / "wheels"
    folder.mkdir()
    for version in ("1.0", "2.0"):
        file = folder / "sample.whl"
        with zipfile.ZipFile(file, "w") as w:
            w.writestr("sample.py", f"version = {version}\n")
            info = f"sample-{version}.dist-info/"
            w.writestr(info+"METADATA", f"Name: sample\nVersion: {version}\n")
            w.writestr(info+"WHEEL", "Root-Is-Purelib: true\nTag: py3-none-any\n")
        digest = hashlib.sha256(file.read_bytes()).hexdigest()
        file.rename(folder / (digest + ".whl"))
        cache["sample==" + version] = digest
    put(path, dict(load(path), wheels=cache))


def exercise(root, options, kind):
    cmd, factory = setup(root, options, "demo")
    kit, owner = root / "kit", root / "review"

    def call(action, name, body):
        text = body if isinstance(body, str) else json.dumps(body)
        return json.loads(subprocess.check_output([*cmd, "do", "factory." + action, name, "--text", text], timeout=360))

    scaffold.create(kit, kind, "demo")
    tree = kit / "project"
    if kind == "scheduled":
        wheels(factory)
        (tree / "requirements.txt").write_text("sample==1.0\n")
        with (tree / "test_worker.py").open("a") as tests:
            tests.write("    def test_dependency(self):\n        import sample\n        self.assertIn(sample.version, (1.0, 2.0))\n")
    rev = stage(tree, factory, "demo")
    archive = factory / f"sources/demo/{rev}.tar.gz"
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    assert call("onboard","templates",{"isolation":"container"})["ready"]
    report = call("prepare", "inspect", {"repo": "local:demo", "revision": rev, "isolation": "container"})
    assert report["status"] == "completed", report
    if kind == "worker":
        code, checks, _, _, _ = scaffold.example(kind, "adopted")
        rule = {"environment":"staging","isolation":"container","editable":["worker.py"],
                "checks":checks,"source":dict(repo="local:demo",revision=rev,archive_sha256=digest,build="python")}
        provision.install(factory, {"intake/adopted.json":provision.encode(rule)})
        adopted = provision.intake(provision.Local(factory.parent, options.binary),factory,"adopted",
                                   {"objective":"Deduplicate records","environment":"staging"})
        assert adopted["ready"], adopted
        receipt = call("objective","adopt",{"program":"adopted","goal":"Deduplicate records","files":{"adopted":{"worker.py":code}}})
        assert receipt["status"] == "completed", receipt
        print("Pinned repository intake and activation passed", flush=True)
    scaffold.draft(owner, "demo", report, digest, kind)
    if kind == "scheduled":
        path = owner / "templates/demo.json"
        put(path, {"editable": ["worker.py", "requirements.txt"]})
        path = owner / "programs/demo.json"
        program = load(path)
        update = {"kind": "dependencies", "goal": "Check sample compatibility", "deploy": True,
                  "files": {"demo": {"requirements.txt": "sample==2.0\n"}}}
        program["maintenance"].extend([update, update, dict(update, files={"demo": {"requirements.txt": "sample==3.0\n"}})])
        put(path, program)
    shutil.copytree(owner, factory, dirs_exist_ok=True)
    published = call("objective", "build", load(kit / "proposal.json"))
    assert published["status"] == "completed", published
    if (kit / "start.json").exists():
        assert call("onboard", "backup", {"program":"demo", "isolation":"container"})["ready"]
        result = call("rollout", "start", load(kit / "start.json"))
        assert result["status"] == "completed", result
    result = call("rollout", "run", load(kit / "request.json"))
    assert result["status"] == "completed", result
    output = result["output"]
    expected = {"api": {"total": 7}, "web": {"html": "<main><h1>&lt;News&gt;</h1></main>"},
                "worker": {"unique": ["a", "b"]}, "scheduled": {"count": 2, "sum": 14}}
    assert (json.loads(output) if isinstance(output, str) else output) == expected[kind], result
    print(kind, "draft, verification, deployment and response passed", flush=True)
    if kind != "scheduled":
        return
    state = factory / "installed/operator"
    discovery = subprocess.check_output([sys.executable, "-B", "-m", "examples.factory.maintenance", "updates",
        "--home",str(factory.parent), "--binary", str(options.binary), "--test-program", "demo"],
        input="sample==1.0\n", text=True, cwd=ROOT)
    advice = json.loads(discovery)
    assert advice["compatible"] and advice["updates"][0]["to"] == "sample==2.0", advice
    print("Discovered the approved update and verified compatibility without activation",flush=True)
    timer = state / "schedules/demo.json"
    active = state / "releases/demo.json"
    call("schedule", "demo", "start")
    for i, task in enumerate(program["maintenance"]):
        # Advance only the due time, between supervisor runs.
        put(timer, dict(load(timer), next_ms=int(time.time()*1000)-1))
        with web_service(cmd):
            for _ in range(360):
                time.sleep(1)
                status = call("schedule", "demo", "status")
                if status.get("blocked") or (status["index"] != i and status.get("last_status") == "completed"):
                    break
            else:
                raise AssertionError(status)
        if i == 4:
            assert status.get("blocked") and load(active)["current"] == updated, status
        else:
            assert not status.get("blocked") and status["last_kind"] == task["kind"], status
            if i == 1:
                assert status["last_prune"] is not None
            if i == 2:
                updated = load(active)["current"]
                assert updated != published["changes"]
                files = call("artifacts", updated["demo"], "files")
                assert files["requirements.txt"] == "sample==2.0\n" and "worker.py" in files
            if i == 3:
                assert load(active)["current"] == updated
        print("Timer", i, status["last_kind"], "incompatible update blocked as expected" if i == 4 else status["last_status"], flush=True)


if __name__ == "__main__":
    parser = arguments()
    parser.add_argument("--kind", choices=scaffold.KINDS)
    args = parser.parse_args()
    if args.backend != "docker":
        parser.error("this local validation uses Docker")
    for starter in ([args.kind] if args.kind else ("scheduled", "api", "web", "worker")):
        with tempfile.TemporaryDirectory() as folder:
            exercise(Path(folder), args, starter)
