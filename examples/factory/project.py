"""Inspect approved source, then optionally test and run the exact inspected archive."""
import argparse
import json
import sys

from . import pool, submit


def inspect(device, name, request, run=False, timeout=420):
    if (not pool.valid(name) or len(name) > 55 or not isinstance(request, dict)
            or set(request) - {"isolation", "repo", "revision", "build", "subdir", "task", "expect"}
            or not {"repo", "revision", "isolation"} <= request.keys()):
        raise ValueError("supply a short job name, repo, full revision and isolation")
    if run and (not isinstance(request.get("expect"), str) or not isinstance(request.get("task"), str)
                or not request["task"].strip()):
        raise ValueError("run requires task and expected stdout")
    query = {k: v for k, v in request.items() if k not in ("task", "expect")}
    prepared = submit.run(device, "inspect-" + name, query, timeout)
    if not run or not passed(prepared):
        return prepared
    plan = prepared["preparation"]
    source = plan["source"]
    if (plan["ready"] is not True or source["repo"] != query["repo"] or source["revision"] != query["revision"]
            or source.get("subdir", "") != query.get("subdir", "")
            or query.get("build", source["build"]) != source["build"]
            or source["backend"] != prepared["backend"]
            or not prepared.get("source_sha256") or source["archive_sha256"] != prepared["source_sha256"]):
        raise RuntimeError("prepared source mismatch")
    job = {"source": source, "task": request["task"], "expect": request["expect"], "isolation": query["isolation"]}
    return submit.run(device, name, job, timeout)


def passed(report):
    return report["status"] == "completed" and report.get("verified") is True and report["cleanup"] == "clear"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("name")
    parser.add_argument("--run", action="store_true", help="execute only after successful preparation")
    args = parser.parse_args()
    try:
        report = inspect(submit.Device.from_env(), args.name, json.load(sys.stdin), args.run)
        outcome, code = submit.completion(report, 420)
        if code == 0 and not passed(report):
            outcome, code = "verification_required", 2
        print(json.dumps(dict(report, outcome=outcome)))
        return code
    except pool.ERRORS as exc:
        print(json.dumps({"error": str(exc), "next": "check both original job names before retrying"}))
        return 2


if __name__ == "__main__":
    sys.exit(main())
