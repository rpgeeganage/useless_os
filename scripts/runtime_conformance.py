"""Exercise one prepared runtime with a disposable device and a new client identity.

All privileges in this script belong to the temporary fixture. Never pair a real client here.
"""
import datetime
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import shutil
import subprocess
import sys
import tempfile
import time

from language_smoke import ROOT, arguments, setup, web_service

ROUTES = {"docker": "container", "gvisor": "gvisor", "kata": "microvm", "openshell": "gateway"}


def local_image_id(image, gateway):
    """Resolve on the same local daemon used by the device, without Docker context or credentials."""
    socket = gateway or "/var/run/docker.sock"
    if not os.path.isabs(socket) or any(c in socket for c in "\r\n\0"):
        raise RuntimeError("invalid_docker_socket")
    if not image or image.startswith("-") or any(c.isspace() for c in image):
        raise RuntimeError("invalid_image")
    docker = shutil.which("docker")
    if not docker:
        raise RuntimeError("docker_cli_missing")
    with tempfile.TemporaryDirectory() as config:
        try:
            observed = subprocess.check_output(
                [docker, "--host", "unix://" + socket, "image", "inspect", "--format", "{{.Id}}", image],
                env={"DOCKER_CONFIG": config, "PATH": "/usr/bin:/bin"}, timeout=10,
                stdin=subprocess.DEVNULL, stderr=subprocess.DEVNULL, text=True).strip()
        except (OSError, subprocess.SubprocessError) as exc:
            raise RuntimeError("image_lookup_failed") from exc
    if not re.fullmatch(r"sha256:[0-9a-f]{64}", observed):
        raise RuntimeError("invalid_image_identity")
    return observed


def first_run(options, image):
    with tempfile.TemporaryDirectory(prefix="factory-onboarding-") as tmp:
        root = Path(tmp)
        binary, factory = setup(root, options, "example")
        config = factory / "runtime.json"
        prepared = json.loads(config.read_text())
        prepared["image"] = image
        config.unlink()
        subprocess.run([*binary, "enroll"], stdout=subprocess.DEVNULL, check=True,
                       env={**os.environ, "USELESS_AUTH_PASSPHRASE": secrets.token_hex(24)})
        client = root / "client"
        client.mkdir()
        env = {"HOME": str(client), "PATH": "/usr/bin:/bin"}

        def cli(*args, code=0):
            result = subprocess.run([sys.executable, "-B", *args], cwd=ROOT, env=env,
                                    text=True, capture_output=True, timeout=500)
            if result.returncode != code:
                raise RuntimeError("unexpected_client_exit")
            return json.loads(result.stdout)

        with web_service(binary) as url:
            start = time.monotonic()
            cmd = ["-m", "examples.factory.onboard", "--profile", "trial", "--url", url]
            ticket = cli(*cmd, code=2)
            assert ticket["status"] == "needs_approval" and ticket["auth_enabled"]
            # The fixture controls both temporary homes. No real enrollment or shell evaluation.
            request = re.fullmatch(r"pair approve trial --device ([0-9a-f]{64}) --expires-at ([0-9]+) --caller-sha256 ([0-9a-f]{64})",
                                   ticket["operator_args"])
            assert request
            subprocess.run([*binary, "pair", "approve", "trial", "--device", request[1],
                            "--expires-at", request[2], "--caller-sha256", request[3]],
                           stdout=subprocess.DEVNULL, check=True)
            absent = cli(*cmd, code=2)
            assert "runtime_not_configured" in absent["blocked"]
            env["USELESS_OS_PROFILE"] = "trial"
            check = ["-m", "examples.factory.onboard"]
            config.write_text(json.dumps(prepared))
            info = cli(*check, code=2)
            if info["status"] != "connected":
                raise RuntimeError(info["status"])
            assert "inline_python_disabled" in info["blocked"]
            assert "no_approved_pipeline" in cli(*check, "repair", code=2)["blocked"]
            route = ROUTES[options.backend]
            wrong = "container" if route == "microvm" else "microvm"
            assert "isolation_unavailable" in cli(*check, "--isolation", wrong, code=2)["blocked"]

            # Exercise named routing without configuring a different live backend.
            directory = factory / "runtimes"
            directory.mkdir()
            (directory / (options.backend + ".json")).write_text(json.dumps({**prepared, "inline_python": True}))
            config.unlink()
            selected = [*check, "--isolation", route]
            assert cli(*selected)["backend"] == options.backend
            assert "runtime_not_configured" in cli(*check, code=2)["blocked"]
            demo = cli(*selected, "--demo", "first-job")
            assert demo["passed"] and demo["backend"] == options.backend and demo["cleanup"] == "clear"
            # New process, same enrollment. Poll instead of resubmitting.
            report = cli("examples/factory/submit.py", "first-job", "--resume")
            assert report["isolation"] == route and report["verified"] and report["cleanup"] == "clear"
            assert report["status"] == "completed" and report["backend"] == options.backend
            assert not json.loads(subprocess.check_output([*binary, "do", "factory.monitor"]))["environments"]
            return {"answer": demo["answer"], "isolation": route, "cleanup": "clear", "pairings": 1,
                    "reconnected": True, "fixture_to_result_ms": round((time.monotonic() - start) * 1000)}


def stages(options):
    common = ["--binary", str(options.binary.resolve()), "--backend", options.backend]
    if options.gateway:
        common += ["--gateway", options.gateway]
    yield "onboarding", None
    if options.suite == "first-run":
        return
    yield "isolation", ["isolation_smoke", *common]
    yield "failure-gate", ["factory_smoke", *common, "--failing"]
    yield "lifecycle", ["factory_smoke", *common]
    yield "repair-recovery-evidence", ["workflow_smoke", *common, "--verifier", str(options.verifier.resolve())]
    if options.suite == "full":
        yield "five-builders", ["language_smoke", *common, "--evidence"]


EDGE_ID = re.compile(r"[a-z0-9][a-z0-9._-]{0,63}")
EDGE_DIGEST = re.compile(r"[0-9a-f]{64}")
EDGE_FIELDS = {
    "identity": ("device", "arch", "runtime_sha256"),
    "capacity": ("memory_mib", "cpus", "free_disk_mib", "temperature_c", "power_w"),
    "refusal": ("reason", "allocations"),
    "job": ("name", "digest", "verified", "boot"),
    "restart": ("before", "after"),
    "readback": ("device", "runtime_sha256", "name", "digest", "verified", "cleanup", "resubmissions"),
}


def edge_parse(raw):
    """Accept only the closed edge record. Unrecorded fields become null."""
    try:
        record = json.loads(raw) if isinstance(raw, (bytes, str)) else raw
    except (ValueError, RecursionError):
        raise ValueError("invalid_edge_record") from None
    allowed = {"schema", "source", *EDGE_FIELDS}
    if not isinstance(record, dict) or set(record) - allowed or record.get("schema") != 1 \
            or record.get("source") not in ("simulated", "recorded"):
        raise ValueError("invalid_edge_record")
    out = {"schema": 1, "source": record["source"]}
    for section, fields in EDGE_FIELDS.items():
        value = record.get(section)
        if value is None:
            out[section] = None
            continue
        if not isinstance(value, dict) or set(value) - set(fields):
            raise ValueError("invalid_edge_record")
        parsed = {}
        for field in fields:
            item = value.get(field)
            if item is not None and not _edge_value(field, item):
                raise ValueError("invalid_edge_record")
            parsed[field] = item
        out[section] = parsed
    return out


def _edge_value(field, item):
    if field in ("runtime_sha256", "digest"):
        return isinstance(item, str) and EDGE_DIGEST.fullmatch(item) is not None
    if field == "verified":
        return type(item) is bool
    if field in ("memory_mib", "cpus", "free_disk_mib", "allocations", "resubmissions"):
        return type(item) is int and 0 <= item <= 10 ** 12
    if field in ("temperature_c", "power_w"):
        return type(item) in (int, float) and -1000 <= item <= 100000
    if field == "cleanup":
        return item in ("clear", "pending", "unknown")
    return isinstance(item, str) and EDGE_ID.fullmatch(item) is not None


def edge_validate(raw, device, runtime_sha256):
    record = edge_parse(raw)
    blocked = []
    identity = record["identity"] or {}
    capacity = record["capacity"] or {}
    refusal = record["refusal"] or {}
    job = record["job"] or {}
    restart = record["restart"] or {}
    readback = record["readback"] or {}
    if identity.get("device") != device or identity.get("runtime_sha256") != runtime_sha256:
        blocked.append("device_mismatch")
    if readback and (readback.get("device") != device or readback.get("runtime_sha256") != runtime_sha256):
        blocked.append("readback_device_mismatch")
    if identity.get("arch") is None or any(capacity.get(k) is None for k in ("memory_mib", "cpus", "free_disk_mib")):
        blocked.append("capacity_unmeasured")
    if refusal.get("reason") not in ("memory_insufficient", "disk_insufficient", "cpu_insufficient") \
            or refusal.get("allocations") != 0:
        blocked.append("refusal_missing")
    if job.get("verified") is not True or not job.get("digest") or not job.get("name"):
        blocked.append("verified_job_missing")
    if not restart.get("before") or not restart.get("after") or restart["before"] == restart["after"] \
            or job.get("boot") != restart.get("before"):
        blocked.append("restart_missing")
    if not readback or any(readback.get(k) != job.get(k) for k in ("name", "digest", "verified")):
        blocked.append("readback_mismatch")
    if readback.get("cleanup") != "clear":
        blocked.append("cleanup_missing")
    if readback.get("resubmissions") != 0:
        blocked.append("resubmitted" if readback.get("resubmissions") else "resubmissions_unknown")
    simulated = record["source"] == "simulated"
    return {"mode": "edge", "source": record["source"], "simulated": simulated, "consistent": not blocked,
            "blocked": blocked, "qualified": False, "physical_support": False,
            "qualification": "blocked" if blocked else "simulated" if simulated else "independent_review_required",
            "record": record}


class SimulatedEdge:
    """Keep durable state in a temporary folder while dropping in-memory sessions."""

    def __init__(self, root, attach=False):
        self.path = Path(root) / "edge.json"
        self.device, self.runtime = "simulated-arm", "a" * 64
        self.capacity = {"memory_mib": 1024, "cpus": 4, "free_disk_mib": 4096}
        if not attach:
            self.path.write_text(json.dumps({"boot": 1, "jobs": {}, "submissions": 0}))

    def load(self):
        return json.loads(self.path.read_text())

    def save(self, state):
        self.path.write_text(json.dumps(state))

    def submit(self, name, memory_mib):
        state = self.load()
        if memory_mib > self.capacity["memory_mib"]:
            return {"reason": "memory_insufficient", "allocations": len(state["jobs"])}
        job = {"name": name, "digest": hashlib.sha256(name.encode()).hexdigest(), "verified": True, "cleanup": "pending",
               "boot": f"boot-{state['boot']}"}
        state["jobs"][name] = job
        state["submissions"] += 1
        self.save(state)
        return dict(job)

    def reboot(self):
        state = self.load()
        before = f"boot-{state['boot']}"
        state["boot"] += 1
        for job in state["jobs"].values():
            job["cleanup"] = "clear"
        self.save(state)
        return {"before": before, "after": f"boot-{state['boot']}"}

    def read(self, name):
        return self.load()["jobs"][name]


def simulated_edge(root, drop_restart=False):
    edge = SimulatedEdge(root)
    refusal = edge.submit("oversized", 4096)
    observed = edge.submit("edge-check", 512)
    job = {k: observed[k] for k in EDGE_FIELDS["job"]}
    submissions = edge.load()["submissions"]
    restart = edge.reboot()
    if drop_restart:
        restart = None
    del edge
    edge = SimulatedEdge(root, attach=True)
    record = {"schema": 1, "source": "simulated",
              "identity": {"device": edge.device, "arch": "aarch64", "runtime_sha256": edge.runtime},
              "capacity": dict(edge.capacity), "refusal": refusal, "job": job, "restart": restart}
    again = edge.read("edge-check")
    record["readback"] = {"device": edge.device, "runtime_sha256": edge.runtime,
                          **{k: again[k] for k in ("name", "digest", "verified", "cleanup")},
                          "resubmissions": edge.load()["submissions"] - submissions}
    return record


def edge_main(argv):
    import argparse
    parser = argparse.ArgumentParser(prog="runtime_conformance.py --edge",
                                     description="Exercise or check one edge recovery record offline.")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--simulate", action="store_true")
    mode.add_argument("--record", type=Path)
    parser.add_argument("--device")
    parser.add_argument("--runtime-sha256")
    options = parser.parse_args(argv)
    try:
        if options.simulate:
            with tempfile.TemporaryDirectory(prefix="factory-edge-") as tmp:
                report = edge_validate(simulated_edge(tmp), "simulated-arm", "a" * 64)
        else:
            if not options.device or not options.runtime_sha256:
                parser.error("--record requires --device and --runtime-sha256")
            with options.record.open("rb") as handle:
                raw = handle.read(65537)
            if len(raw) > 65536:
                raise ValueError("invalid_edge_record")
            report = edge_validate(raw, options.device, options.runtime_sha256)
    except (OSError, ValueError):
        report = {"mode": "edge", "consistent": False, "qualified": False, "blocked": ["invalid_edge_record"],
                  "next": "Correct the edge record format and rerun with the independently pinned identity."}
    print(json.dumps(report))
    return 0 if report["consistent"] else 1


def main():
    if sys.argv[1:2] == ["--edge"]:
        return edge_main(sys.argv[2:])
    parser = arguments()
    parser.description = __doc__
    parser.add_argument("--trials", type=int, choices=range(1, 21), default=1, help="fresh scripted enrollments")
    parser.add_argument("--suite", choices=("first-run", "standard", "full"), default="standard")
    parser.add_argument("--verifier", type=Path, default=ROOT / "target/debug/examples/verify_factory")
    parser.add_argument("--verbose", action="store_true", help="show private diagnostic output on stderr")
    options = parser.parse_args()
    if not __debug__:
        parser.error("checks require Python assertions")
    if not options.binary.is_file() or (options.suite != "first-run" and not options.verifier.is_file()):
        parser.error("build the useless binary and verify_factory example first")
    report = run_suite(options)
    print(json.dumps(report))
    return 0 if report["passed"] else 1


def run_suite(options):
    report = {"backend": options.backend, "suite": options.suite, "checks": [],
              "started_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds"),
              "vm_attestation": False, "passed": False}
    for name, args in stages(options):
        now = time.monotonic()
        row = {"name": name, "passed": False}
        report["checks"].append(row)
        print(f'Checking {name}', file=sys.stderr, flush=True)
        try:
            image = options.image
            if options.backend != "openshell":
                # Re-resolve the requested tag before each stage. Run only by immutable ID.
                image = local_image_id(options.image, options.gateway)
                row["image_id"] = image
                if report.setdefault("image_id", image) != image:
                    raise RuntimeError("changed_image")
            if args:
                script, *flags = args
                result = subprocess.run([sys.executable, "-B", str(ROOT / "scripts" / (script + ".py")),
                                         *flags, "--image", image],
                                        cwd=ROOT, stdout=sys.stderr if options.verbose else subprocess.DEVNULL,
                                        stderr=None if options.verbose else subprocess.DEVNULL,
                                        env={k:v for k,v in os.environ.items() if k!="PYTHONOPTIMIZE"})
                if result.returncode:
                    raise RuntimeError("stage_failed")
            else:
                runs = [first_run(options, image) for _ in range(options.trials)]
                row.update(runs[0])
                row.update(pairings=len(runs), scripted=True, independent=False,
                           trial_ms=[r["fixture_to_result_ms"] for r in runs])
            row["passed"] = True
        except (OSError, subprocess.SubprocessError, ValueError, KeyError, RuntimeError, AssertionError) as exc:
            if options.verbose:
                import traceback
                traceback.print_exc()
            row["error"] = str(exc) if isinstance(exc, RuntimeError) and re.fullmatch("[a-z_]+",str(exc)) else type(exc).__name__
            break
        finally:
            row["duration_ms"] = round((time.monotonic() - now) * 1000)
    else:
        report["passed"] = True
    return report


if __name__ == "__main__":
    sys.exit(main())
