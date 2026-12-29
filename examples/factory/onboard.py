"""Check task readiness. Only --demo submits a job. Never approve your own pairing."""
import argparse
import http.client
import json
import os
import sys

from scripts import agent_setup
from .submit import Device, ISOLATION, onboard, run, tasks, verification_preflight


def connect(args):
    if not args.profile:
        if args.url:
            raise ValueError("--url requires --profile")
        return Device.from_env(), None
    if os.getenv("USELESS_OS_TOKEN_FILE") or os.getenv("USELESS_OS_PROFILE") not in (None, "", args.profile):
        raise ValueError("use one profile or one named token file")
    if args.url:
        if os.getenv("USELESS_OS_URL") and agent_setup.origin(os.environ["USELESS_OS_URL"]) != agent_setup.origin(args.url):
            raise ValueError("device origin mismatch")
        profile = agent_setup.execute(argparse.Namespace(command="connect", profile=args.profile, url=args.url,
                                                       evaluation=False, probe=False, from_env=False))
        if not profile["ready_for_work"]:
            return None, profile
    return Device(*agent_setup.factory_caller(args.profile, args.url or os.getenv("USELESS_OS_URL"))), None


def demo(device, name, check):
    """Submit a fixed, client-owned example. Never execute code returned by discovery."""
    if check.get("ready") is not True or check["task"] != "first-run":
        raise ValueError("require first-run readiness")
    job = {"python": "print(6 * 7)", "expect": "42", "isolation": check["isolation"]}
    report = run(device, name, job, 420)
    passed = (report.get("status") == "completed" and report.get("verified") is True
              and report.get("cleanup") == "clear" and report.get("backend") == check["backend"]
              and report.get("name") == name and report.get("isolation") == check["isolation"]
              and str(report.get("output")).rstrip("\r\n") == "42")
    return {"name": name, "backend": report.get("backend"), "status": report.get("status"),
            "cleanup": report.get("cleanup"), "passed": passed, "answer": "42" if passed else None}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("task", nargs="?", choices=tasks(), default="first-run")
    parser.add_argument("--profile", help="existing verified client profile, or supply --url to pair")
    parser.add_argument("--url", help="trusted device origin for requested pairing")
    parser.add_argument("--pipeline")
    parser.add_argument("--program")
    parser.add_argument("--event", choices=("alert", "test_failure", "github_issue"))
    choices = parser.add_mutually_exclusive_group()
    choices.add_argument("--isolation", choices=ISOLATION, default="managed")
    choices.add_argument("--candidate", choices=sorted(set(ISOLATION)-{"managed"}), action="append",
                         help="repeat in preference order for approved alternatives")
    parser.add_argument("--language", choices=("python", "node", "go", "rust"))
    parser.add_argument("--session", action="store_true")
    parser.add_argument("--test-only", action="store_true")
    parser.add_argument("--min-ram-mib", type=int)
    parser.add_argument("--min-free-mib", type=int)
    parser.add_argument("--ref", help="approved workflow reference")
    parser.add_argument("--headroom", action="store_true", help="check the private-check capacity profile")
    parser.add_argument("--demo", metavar="JOB", help="run the fixed arithmetic check with this fresh job name")
    args = parser.parse_args()
    if args.demo is not None and (args.task != "first-run" or not args.demo):
        parser.error("--demo needs a job name and the first-run task")
    workflow = tasks()[args.task]["onboard_scope"] == "workflow"
    if workflow != (args.ref is not None):
        parser.error("--ref is required for workflow tasks only")
    if workflow and (args.isolation != "managed" or args.candidate or args.pipeline or args.program or args.event
                     or args.language or args.session or args.test_only or args.min_ram_mib is not None
                     or args.min_free_mib is not None):
        parser.error("workflow tasks take only --ref")
    if args.headroom and args.task != "private-check":
        parser.error("--headroom requires the private-check task")
    if args.task == "private-check" and (args.isolation != "managed" or args.candidate or args.pipeline
                                         or args.program or args.event or args.language or args.session
                                         or args.test_only or args.min_ram_mib is not None
                                         or args.min_free_mib is not None):
        parser.error("private-check takes only a verification reference on stdin")
    try:
        device, pending = connect(args)
        if pending:
            print(json.dumps(pending))
            return 2
        if workflow:
            from .native import ready
            check = ready(device, args.task, args.ref)
            print(json.dumps(check))
            return 0 if check.get("ready") is True else 2
        if args.task == "private-check":
            check = verification_preflight(device, json.load(sys.stdin), args.headroom)
            print(json.dumps(check))
            return 0 if check["ready"] else 2
        limits = {key: value for key, value in vars(args).items() if key.startswith("min_") and value is not None}
        check = onboard(device, args.task, args.isolation, args.pipeline, args.event, args.program,
                        language=args.language, session=args.session, test_only=args.test_only,
                        candidates=args.candidate, **limits)
        if not check.get("ready") or not args.demo:
            print(json.dumps(check))
            return 0 if check.get("ready") is True else 2
        result = demo(device, args.demo, check)
        print(json.dumps(result))
        return 0 if result["passed"] else 2
    except (agent_setup.SetupError, OSError, http.client.HTTPException, ValueError, KeyError, RuntimeError) as exc:
        error = {"ready": False, "error": str(exc)}
        if args.demo:
            error.update(job=args.demo, next="check factory.status before retrying")
        print(json.dumps(error), file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
