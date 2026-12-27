"""Run reviewed example projects through a real, offline Useless OS sandbox."""
import argparse
import contextlib
import os
import signal
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]


@contextlib.contextmanager
def web_service(binary):
    """Keep the temporary web server and its owner in a dedicated process group."""
    with subprocess.Popen([*binary, "web", "--listen", "127.0.0.1:0"], stdout=subprocess.PIPE,
                          text=True, start_new_session=True) as server:
        try:
            origin = server.stdout.readline().strip().removeprefix("web ")
            if not origin.startswith("http://127.0.0.1:"):
                raise RuntimeError("disposable service unavailable")
            yield origin
        finally:
            with contextlib.suppress(ProcessLookupError):
                os.killpg(server.pid, signal.SIGTERM)
            try:
                server.wait(timeout=10)
            except subprocess.TimeoutExpired:
                with contextlib.suppress(ProcessLookupError):
                    os.killpg(server.pid, signal.SIGKILL)
                server.wait()


def stage(checkout, factory, alias):
    def git(*args):
        return subprocess.check_output(["git", "-c", "core.hooksPath=/dev/null", *args], cwd=checkout)

    git("init", "-qb", "main")
    git("add", ".")
    git("-c", "user.name=Example", "-c", "user.email=example@example.invalid",
        "-c", "commit.gpgsign=false", "commit", "-qm", "Worker example")
    revision = git("rev-parse", "HEAD").decode().strip()
    folder = factory / "sources" / alias
    folder.mkdir(parents=True)
    (folder / (revision + ".tar.gz")).write_bytes(git("archive", "--format=tar.gz", "--prefix=app/", revision))
    return revision


def setup(root, options, alias):
    home, trusted = root / "device", root / "trusted"
    binary = [str(options.binary.resolve()), "--home", str(home)]
    shutil.copytree(ROOT / "trusted", trusted)
    subprocess.check_output([*binary, "--trusted", str(trusted), "init"])
    subprocess.check_output([*binary, "boot"])
    factory = home / "factory"
    factory.mkdir(exist_ok=True)
    (factory / "runtime.json").write_text(json.dumps({
        "backend": options.backend, "image": options.image, "repositories": ["local:" + alias],
        "gateway": options.gateway or ("openshell" if options.backend == "openshell" else "")}))
    return binary, factory


def arguments():
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path, default=ROOT / "target/debug/useless")
    parser.add_argument("--backend", choices=("docker", "kata", "gvisor", "openshell"), default="docker")
    parser.add_argument("--image", required=True)
    parser.add_argument("--gateway")
    return parser


def validate(root, options):
    binary, factory = setup(root, options, "projects")
    checkout = root / "checkout"
    shutil.copytree(ROOT / "examples/factory/projects", checkout,
                    ignore=shutil.ignore_patterns("__pycache__", "target", "node_modules"))
    shutil.copytree(ROOT / "examples/factory/worker", checkout / "worker",
                    ignore=shutil.ignore_patterns("__pycache__"))
    revision = stage(checkout, factory, "projects")
    status = json.loads(subprocess.check_output([*binary, "do", "sandbox.status"]))
    if status["status"] != "connected" or not status["jobs_eligible"]:
        raise RuntimeError(status)
    for language in options.builders:
        log = language in {"python", "make"}
        task = {"source": {"repo": "local:projects", "backend": options.backend, "build": language,
                           "subdir": "worker" if log else language, "revision": revision},
                "task": "FAIL: test_total\n" if log else "50 -8\n", "expect": json.dumps({"tests_run": None, "failures": ["test_total"]}) if log else "42"}
        query = {key: value for key, value in task["source"].items() if key != "backend"}
        prepared = json.loads(subprocess.check_output(
            [*binary, "do", "factory.prepare", "inspect-" + language, "--text", json.dumps(query)], timeout=240))
        plan = prepared.get("preparation", {})
        if (prepared.get("verified") is not True or prepared["cleanup"] != "clear"
                or plan.get("builder") != language or plan["source"]["archive_sha256"] != prepared["source_sha256"]):
            raise RuntimeError(prepared)
        task["source"] = plan["source"]
        report = json.loads(subprocess.check_output(
            [*binary, "do", "factory.submit", "check-" + language, "--text", json.dumps(task)], timeout=420))
        if report["status"] != "completed" or report["verified"] is not True or report["cleanup"] != "clear":
            raise RuntimeError(report)
        print(language, "inspected, passed and removed", flush=True)
        if options.evidence:
            # Rebuild independently and fingerprint each language's actual entry point.
            path = factory / f"pipelines/{language}/factory.yaml"
            path.parent.mkdir(parents=True)
            spec = {"source": task["source"], "editable": ["proof.txt"],
                    "holdouts": [{"input": task["task"], "expect": task["expect"]}]}
            path.write_text(json.dumps({"apiVersion": "useless.os/v1alpha1", "kind": "SoftwareFactory", "spec": spec}))
            request = {"pipeline": language, "goal": "Record build check", "files": {"proof.txt": "checked\n"}}
            name = "proof-" + language
            done = json.loads(subprocess.check_output(
                [*binary, "do", "factory.execute", name, "--text", json.dumps(request)], timeout=630))
            if done.get("verification") != "passed" or done["cleanup"] != "clear":
                raise RuntimeError(done)
            sbom = json.loads(subprocess.check_output([*binary, "do", "factory.artifacts", name, "--text", "sbom"]))
            worker = sbom["metadata"]["component"]
            assert worker["hashes"][0]["content"] == done["worker_sha256"]
            assert worker["name"] == {"rust": "target/debug/worker", "python": "worker.py",
                                     "node": "worker.js"}.get(language, "worker")
            print(language, "verified worker fingerprint", flush=True)


if __name__ == "__main__":
    parser = arguments()
    parser.add_argument("--evidence", action="store_true", help="also run a signed pipeline for each language")
    parser.add_argument("--builders", nargs="+", choices=("rust", "go", "node", "make", "python"), default=["rust", "go", "node", "make", "python"])
    with tempfile.TemporaryDirectory(prefix="factory-languages-") as folder:
        validate(Path(folder), parser.parse_args())
