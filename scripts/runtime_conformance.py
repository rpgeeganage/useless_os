"""Exercise one prepared runtime with a disposable device and a new client identity.

All privileges in this script belong to the temporary fixture. Never pair a real client here.
"""
import datetime
import json
import os
from pathlib import Path
import re
import secrets
import subprocess
import sys
import tempfile
import time

from language_smoke import ROOT, arguments, setup, web_service

ROUTES = {"docker": "container", "gvisor": "gvisor", "kata": "microvm", "openshell": "gateway"}


def first_run(options):
    with tempfile.TemporaryDirectory(prefix="factory-onboarding-") as tmp:
        root = Path(tmp)
        binary, factory = setup(root, options, "example")
        config = factory / "runtime.json"
        prepared = json.loads(config.read_text())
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
    common = ["--binary", str(options.binary.resolve()), "--backend", options.backend, "--image", options.image]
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


def main():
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
    report = {"backend": options.backend, "suite": options.suite, "checks": [],
              "started_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds"),
              "vm_attestation": False, "passed": False}
    for name, args in stages(options):
        now = time.monotonic()
        row = {"name": name, "passed": False}
        report["checks"].append(row)
        print(f'Checking {name}', file=sys.stderr, flush=True)
        try:
            if args:
                script, *flags = args
                result = subprocess.run([sys.executable, "-B", str(ROOT / "scripts" / (script + ".py")), *flags],
                                        cwd=ROOT, stdout=sys.stderr if options.verbose else subprocess.DEVNULL,
                                        stderr=None if options.verbose else subprocess.DEVNULL,
                                        env={k:v for k,v in os.environ.items() if k!="PYTHONOPTIMIZE"})
                if result.returncode:
                    raise RuntimeError("stage_failed")
            else:
                runs = [first_run(options) for _ in range(options.trials)]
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
    print(json.dumps(report))
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    sys.exit(main())
