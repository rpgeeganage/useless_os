"""Submit one factory job over A2C or collect its result. Python standard library only."""
import argparse
import http.client
import json
import os
from pathlib import Path
import sys
import time
from urllib.parse import urlsplit
import uuid


class Device:
    @classmethod
    def from_env(cls):
        path = os.getenv("USELESS_OS_TOKEN_FILE")
        profile = os.getenv("USELESS_OS_PROFILE")
        if profile:
            if path:
                raise ValueError("Select either USELESS_OS_PROFILE or USELESS_OS_TOKEN_FILE.")
            if not __package__:
                sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
            from scripts import agent_setup
            try:
                return cls(*agent_setup.factory_caller(profile, os.getenv("USELESS_OS_URL")))
            except agent_setup.SetupError as exc:
                raise ValueError(f"Cannot use paired profile ({exc}). See docs/AGENT_SETUP.md.") from None
        if not path:
            raise ValueError("Set USELESS_OS_PROFILE to a paired profile or USELESS_OS_TOKEN_FILE to a named token file. See docs/AGENT_SETUP.md.")
        return cls(os.getenv("USELESS_OS_URL", "http://127.0.0.1:8787"), Path(path).read_text().strip())

    def __init__(self, endpoint, token):
        url = urlsplit(endpoint)
        if not url.hostname or url.username is not None or url.path not in ("", "/") or url.query or url.fragment:
            raise ValueError("USELESS_OS_URL must be a device origin")
        if url.scheme == "https":
            connection = http.client.HTTPSConnection
        elif url.scheme == "http" and url.hostname in {"localhost", "127.0.0.1", "::1"}:
            connection = http.client.HTTPConnection
        else:
            raise ValueError("use HTTPS or an HTTP loopback tunnel")
        if not token or not token.isascii() or not token.isprintable():
            raise ValueError("invalid token file")
        self.connect = lambda: connection(url.hostname, url.port, timeout=45)
        self.headers = {"Authorization": "Bearer " + token, "Content-Type": "application/json"}
        self.session = uuid.uuid4().hex
        self.seq = 0

    def request(self, path, payload=None):
        # Never follow redirects with a credential.
        client = self.connect()
        try:
            body = None if payload is None else json.dumps(payload).encode()
            client.request("GET" if body is None else "POST", path, body, self.headers)
            response = client.getresponse()
            if response.status != 200:
                raise RuntimeError(f"device returned HTTP {response.status}")
            return json.loads(response.read(1024 * 1024))
        finally:
            client.close()

    def call(self, action, **args):
        self.seq += 1
        call_id = uuid.uuid4().hex
        reply = self.request("/a2c", {
            "type": "ACTION", "seq": self.seq, "session_id": self.session,
            "tool_call_id": call_id, "tool": action, "args": args,
        })
        if (reply.get("type") != "TOOL_RESULT" or reply.get("session_id") != self.session
                or reply.get("tool_call_id") != call_id):
            raise RuntimeError(f"unmatched {action} response")
        if reply.get("status") != "success":
            error = RuntimeError(f"{action} denied or unavailable")
            detail = reply.get("error")
            error.reason = detail.get("message") if isinstance(detail, dict) else None
            raise error
        return json.loads(reply["output"])


VERIFICATION_ISOLATION = ("container", "gvisor", "microvm")


def verification_request(check_id, version, isolation="container"):
    """Return the disjoint verification submit body. The reference grants no access."""
    if not check_id or not version:
        raise ValueError("verification id and version are required")
    if isolation not in VERIFICATION_ISOLATION:
        raise ValueError("unsupported verification isolation")
    return {"verification": check_id, "version": version, "isolation": isolation}


def tasks():
    return json.loads((Path(__file__).resolve().parents[2] / "src/factory/tasks.json").read_text())


def preflight(device, catalog=None):
    """Return caller and runtime prerequisites without submitting work or reading GitHub."""
    tools = {t["name"] for t in device.request("/a2c/tools")["tools"]}
    runtime = device.call("sandbox.status") if "sandbox.status" in tools else {}
    if catalog is None:
        catalog = device.call("factory.discover") if "factory.discover" in tools else {}
    blocked = sorted({"factory.status", "sandbox.status"} - tools)
    if runtime.get("status") != "connected":
        blocked.append(runtime.get("status") or "runtime_unavailable")
    if not runtime.get("jobs_eligible"):
        blocked.append("jobs_unavailable")
    routes = {}
    for name, entry in catalog.get("pipelines", {}).items():
        reasons = blocked + sorted({"factory.execute", "factory.artifacts"} - tools)
        if entry.get("requirements"):
            reasons.append(entry["requirements"])
        if entry.get("build") not in runtime.get("build", []):
            reasons.append("unsupported_builder")
        issue = list(reasons)
        if not entry.get("github") or entry["github"].lower() == "owner/repo":
            issue.append("github_source_required")
        if not entry.get("builder"):
            issue.append("agent_builder_required")
        routes[name] = {
            "github": entry.get("github"), "build": entry.get("build"), "change_blockers": reasons,
            "issue_blockers": issue, "draft_eligible": not issue and entry.get("publish") is True and "factory.publish" in tools,
            "events": entry.get("events", []) if "factory.event" in tools else [],
            "resumable": entry.get("resumable") is True and "factory.resume" in tools,
        }
    missing = {name: sorted(set(task["actions"]) - tools) for name, task in tasks().items()}
    return {"missing_actions": missing, "backend": runtime.get("backend"), "jobs_eligible": runtime.get("jobs_eligible") is True, "status": runtime.get("status"), "blocked": blocked,
            "parallel_jobs": runtime.get("parallel_jobs"), "queue_capacity": runtime.get("queue_capacity"),
            "inline_python": not blocked and runtime.get("inline_python") is True and "sandbox.run" in tools,
            "inline_languages": runtime.get("inline_languages") or [] if not blocked and "sandbox.run" in tools else [],
            "sessions": not blocked and "sandbox.run" in tools and runtime.get("sessions") is True,
            "model_mode": runtime.get("model_mode"),
            "generate_python": not blocked and runtime.get("generate_python") is True and "factory.solve" in tools,
            "tools": sorted(t for t in tools if t.startswith(("factory.", "sandbox."))), "pipelines": routes}


ISOLATION = {"managed": None, "container": "docker", "gateway": "openshell", "gvisor": "gvisor", "microvm": "kata"}


def onboard(device, task, isolation="managed", pipeline=None, event=None, program=None, language=None,
            test_only=False, session=False, candidates=None, **limits):
    """Check the exact route. Never retry using a less restrictive backend."""
    if not isinstance(isolation, str) or isolation not in ISOLATION or task not in tasks():
        raise ValueError("unsupported isolation or factory task")
    if tasks()[task]["onboard_scope"] == "workflow":
        raise ValueError("workflow tasks need an approved ref")
    if tasks()[task]["onboard_scope"] == "verification":
        raise ValueError("private-check needs an approved verification reference")
    if candidates is not None:
        if (isolation != "managed" or not isinstance(candidates, list) or not 1 <= len(candidates) <= 4
                or any(not isinstance(c, str) or c not in ISOLATION or not ISOLATION[c] for c in candidates)
                or len(set(candidates)) != len(candidates)):
            raise ValueError("invalid isolation candidates")
        opts = {"candidates": candidates}
    else:
        opts = {"isolation": isolation}
    if set(limits) - {"min_free_mib", "min_ram_mib"}:
        raise ValueError("invalid capacity constraint")
    opts.update(limits)
    if session:
        opts["session"] = True
    if test_only:
        opts["test_only"] = True
    if language is not None:
        opts["language"] = language
    if program is not None:
        opts["program"] = program
    if pipeline is not None:
        opts["pipeline"] = pipeline
    if event is not None:
        opts["event"] = event
    result = device.call("factory.onboard", target=task, text=json.dumps(opts))
    if candidates is not None:
        isolation = result.get("isolation")
        if isolation not in candidates:
            raise RuntimeError("unexpected isolation selection")
    if result.get("task") != task or result.get("isolation") != isolation:
        raise RuntimeError("unexpected onboarding response")
    if result.get("ready") is True and ISOLATION[isolation] and result.get("backend") != ISOLATION[isolation]:
        raise RuntimeError("requested isolation unavailable")
    return result


def verification_job(job):
    return (isinstance(job, dict) and set(job) == {"verification", "version", "isolation"}
            and job.get("isolation") in VERIFICATION_ISOLATION
            and all(isinstance(job[key], str) and 1 <= len(job[key]) <= 48
                    and all(c in "abcdefghijklmnopqrstuvwxyz0123456789-" for c in job[key])
                    for key in ("verification", "version")))


def verification_preflight(device, reference, headroom=False):
    """Inspect a reference without allocating a job or exposing the check definition."""
    if not verification_job(reference):
        raise ValueError("invalid verification reference")
    tools = {item["name"] for item in device.request("/a2c/tools")["tools"]}
    if {"factory.discover", "factory.onboard", "sandbox.status", "factory.submit", "factory.status"} - tools:
        raise RuntimeError("missing factory permissions")
    catalog = device.call("factory.discover")
    if not isinstance(catalog, dict) or not isinstance(catalog.get("verification"), dict):
        raise RuntimeError("verification unavailable")
    options = {**reference, "headroom": True} if headroom else reference
    # Older devices only accept the reference on the build target.
    target = "private-check" if catalog["verification"].get("task") == "private-check" else "build"
    expected = "private-check" if target == "private-check" else "verification"
    isolation = reference["isolation"]
    if isolation != "container" and (target != "private-check"
                                     or isolation not in (catalog["verification"].get("isolations") or [])):
        raise RuntimeError("verification isolation unavailable")
    ready = device.call("factory.onboard", target=target, text=json.dumps(options, separators=(",", ":")))
    if (not isinstance(ready, dict) or ready.get("task") != expected
            or ready.get("isolation") != isolation or ready.get("request", reference) != reference
            or "cases" in ready or "expect" in str(ready) or ready.get("native_fallback")):
        raise RuntimeError("verification preflight blocked")
    allowed = (ready.get("ready") is True and ready.get("blocked") == []
               and ready.get("missing_actions", []) == []
               and (not headroom or isinstance(ready.get("headroom"), dict)))
    public_reasons = {
        "missing_isolation", "runtime_unavailable", "jobs_unavailable", "engine_unavailable",
        "verification_profile_missing", "verification_profile_changed", "engine_cli_missing",
        "architecture_unknown", "architecture_unsupported", "capacity_or_policy_limit",
        "memory_insufficient", "cpu_insufficient", "disk_insufficient",
        "memory_unknown", "cpu_unknown", "disk_unknown",
    }
    blocked = ready.get("blocked")
    reasons = [reason for reason in blocked if isinstance(reason, str) and reason in public_reasons] if isinstance(blocked, list) else []
    return {"task": expected, "ready": allowed, "isolation": isolation,
            "blocked": [] if allowed else sorted(set(reasons)) or ["verification_unavailable"], "submitted": False}


def verification_resume(device, name, reference, timeout):
    """Read back the original check without submitting."""
    if not verification_job(reference):
        raise ValueError("invalid verification reference")
    text = json.dumps(reference, separators=(",", ":"), ensure_ascii=False)
    report = device.call("factory.status", target=name, text=text)
    if not isinstance(report, dict) or report.get("request_matches") is not True:
        raise RuntimeError("cannot confirm the original verification request")
    deadline = time.monotonic() + timeout
    while True:
        if not isinstance(report, dict) or report.get("name") != name or report.get("verification") is not True:
            raise RuntimeError("unexpected job or runtime")
        if report.get("status") not in ("queued", "running") or time.monotonic() >= deadline:
            return report
        time.sleep(1)
        report = device.call("factory.status", target=name)


FEEDBACK = ("public_project_failure", "unmet_acceptance", "unavailable_infrastructure", "exhausted_attempts")


def verification_feedback(device, name):
    """Return one coarse category for an eligible failed check."""
    try:
        view = device.call("factory.status", target=name, text="feedback")
    except RuntimeError:
        return {"category": "feedback_unavailable", "next": None}
    if not isinstance(view, dict) or view.get("category") not in FEEDBACK:
        raise RuntimeError("unexpected feedback")
    result = {"category": view["category"], "next": "propose" if view.get("next") == "propose" else None}
    if view.get("stability") in ("stable_failure", "unstable", "not_repeated", "repeat_unavailable"):
        result["stability"] = view["stability"]
    return result


RECEIPT_OUTCOMES = ("pass", "fail", "inconclusive", "invalid", "unavailable")


def verification_receipt(device, name, version, base, head):
    """Read the device's verdict on a stored receipt checked with the operator's pinned key."""
    expected = {"version": version, "base": base, "head": head}
    if not all(isinstance(value, str) and value for value in expected.values()):
        raise ValueError("supply version, base and head")
    view = device.call("factory.status", target=name,
                       text=json.dumps({"receipt": expected}, separators=(",", ":")))
    if (not isinstance(view, dict) or view.get("job") != name
            or any(view.get(key) != value for key, value in expected.items())
            or view.get("outcome") not in RECEIPT_OUTCOMES):
        raise RuntimeError("unexpected receipt")
    cleanup = view.get("cleanup")
    cleanup = cleanup if isinstance(cleanup, str) and len(cleanup) <= 32 else None
    if view["outcome"] == "pass" and cleanup != "clear":
        raise RuntimeError("unexpected receipt")
    return {"job": name, **expected, "outcome": view["outcome"], "cleanup": cleanup}


def route(job):
    if not isinstance(job, dict):
        raise ValueError("expected a JSON object on stdin")
    if verification_job(job):
        return "factory.submit", "verification"
    if "verification" in job:
        raise ValueError("invalid verification reference")
    if "pipeline" in job:
        if "event" in job:
            return "factory.event", "incidents"
        return "factory.execute", "repair" if job.get("files") or job.get("renames") else "model"
    if "repo" in job:
        return "factory.prepare", "prepare"
    if "goal" in job:
        return "factory.solve", "solve"
    return ("sandbox.run", "sandbox") if "python" in job or "code" in job else ("factory.submit", "build")


def run(device, name, job, timeout):
    if job is not None:
        tool, task = route(job)
        if task == "verification":
            if not verification_preflight(device, job)["ready"]:
                raise RuntimeError("verification preflight blocked")
            text = json.dumps(job, separators=(",", ":"), ensure_ascii=False)
            try:
                report = device.call(tool, target=name, text=text)
            except (OSError, http.client.HTTPException, RuntimeError):
                report = device.call("factory.status", target=name, text=text)
                if not isinstance(report, dict) or report.get("request_matches") is not True:
                    raise RuntimeError("cannot confirm the original verification request")
            deadline = time.monotonic() + timeout
            while True:
                if not isinstance(report, dict) or report.get("name") != name or report.get("verification") is not True:
                    raise RuntimeError("unexpected job or runtime")
                if report.get("status") not in ("queued", "running") or time.monotonic() >= deadline:
                    return report
                time.sleep(1)
                report = device.call("factory.status", target=name)
        available = {item["name"] for item in device.request("/a2c/tools")["tools"]}
        if {"sandbox.status", tool, "factory.status"} - available:
            raise RuntimeError("missing factory permissions")
        if "candidates" in job and ("isolation" in job or not job["candidates"]):
            raise ValueError("supply either candidates or an exact isolation")
        if job.keys() & {"isolation", "code", "test_only", "session", "candidates", "min_free_mib", "min_ram_mib"}:
            job = dict(job)
            options = {k: job.pop(k) for k in ("candidates", "min_free_mib", "min_ram_mib") if k in job}
            gateway = onboard(device, task, job.get("isolation", "managed"), job.get("pipeline"), job.get("event"),
                              language=job.get("language"), test_only=job.get("test_only", False),
                              session="session" in job, **options)
            job["isolation"] = gateway["isolation"]
            if "workflow_sha256" in job and (gateway.get("pipeline") or {}).get("workflow_sha256") != job["workflow_sha256"]:
                raise RuntimeError("approved workflow changed")
            if gateway.get("ready") is not True or gateway.get("blocked") or gateway.get("missing_actions"):
                raise RuntimeError("task blocked: " + ", ".join(gateway.get("blocked") or gateway.get("missing_actions") or ["not ready"]))
        else:
            gateway = device.call("sandbox.status")
        if gateway["status"] != "connected" or gateway.get("jobs_eligible") is False:
            raise RuntimeError("sandbox runtime unavailable")
        if tool == "factory.submit" and isinstance(job.get("source"), dict):
            backend = gateway.get("backend")
            if backend not in ("docker", "openshell", "kata", "gvisor"):
                raise RuntimeError("unknown sandbox backend")
            if job["source"].get("backend", backend) != backend:
                raise RuntimeError("requested backend does not match the device")
            job = {**job, "source": {**job["source"], "backend": backend}}
        if "isolation" not in job and tool == "factory.solve" and gateway.get("generate_python") is not True:
            raise RuntimeError("Python generation is disabled")
        if "isolation" not in job and "python" in job and tool == "sandbox.run" and gateway.get("inline_python") is not True:
            raise RuntimeError("inline Python is disabled")
        report = device.call(tool, target=name, text=json.dumps(job, separators=(",", ":"), ensure_ascii=False))
    else:
        report = device.call("factory.status", target=name)
    deadline = time.monotonic() + timeout
    while True:
        if not isinstance(report, dict) or report.get("name", name) != name:
            raise RuntimeError("unexpected job or runtime")
        if job is not None and "isolation" in job:
            if (report.get("name") != name or report.get("isolation") != job["isolation"]
                    or report.get("backend") != gateway["backend"]):
                raise RuntimeError(f"unexpected job or runtime, inspect factory.status for {name} before retrying")
        if job and "workflow_sha256" in job and report.get("workflow_sha256") != job["workflow_sha256"]:
            raise RuntimeError("device returned a different workflow")
        if report["status"] not in ("queued", "running") or time.monotonic() >= deadline:
            return report
        time.sleep(1)
        report = device.call("factory.status", target=name)


def verified_change(report):
    return (report.get("status") == "completed" and report.get("cleanup") == "clear"
            and report.get("verified") is True and report.get("verification") == "passed")


def collect_evidence(device, name):
    report = device.call("factory.status", target=name)
    if not verified_change(report):
        raise RuntimeError("require a completed, verified change and clear cleanup")
    packet = {part: device.call("factory.artifacts", target=name, text=part)
              for part in ("manifest", "files", "patch", "sbom")}
    if not report.get("artifact_sha256") or packet["patch"]["artifact_sha256"] != report["artifact_sha256"]:
        raise RuntimeError("artifact differs from status")
    return packet


def runtime_history(device):
    """Only disclose fixed backend labels and observed numerical distributions."""
    report = device.call("factory.jobs")
    if not isinstance(report, dict) or not isinstance(report.get("jobs"), list):
        raise RuntimeError("invalid job history")
    count = len(report["jobs"])
    if not count:
        return {"window": 0, "runtimes": {}}
    analytics = report.get("analytics")
    if (not isinstance(analytics, dict) or analytics.get("window") != count
            or not isinstance(analytics.get("runtimes"), dict)):
        raise RuntimeError("runtime history unavailable")

    def number(row, key):
        value = row.get(key) if isinstance(row, dict) else None
        if type(value) is not int or value < 0:
            raise RuntimeError("invalid runtime measurement")
        return value

    groups = {}
    for backend in ISOLATION.values():
        if not backend or backend not in analytics["runtimes"]:
            continue
        row = analytics["runtimes"][backend]
        group = {k: number(row, k) for k in ("jobs", "verified_clear")}
        for key in ("execution_ms", "cpu_usec", "memory_peak_bytes"):
            sample = row.get(key)
            group[key] = None if sample is None else {
                field: number(sample, field) for field in ("samples", "mean", "p95")}
        groups[backend] = group
    return {"window": count, "runtimes": groups}


def summary(report):
    """Only export device lifecycle fields. Exclude inputs, names, errors and worker output."""
    fields = ("backend", "isolation", "tool", "language", "test_only", "provision_retries", "stage", "status", "submitted_ms", "started_ms", "stage_started_ms",
              "finished_ms", "interrupted_ms", "attempt", "max_attempts", "agent_calls", "estimated_cost_micros",
              "coverage_percent", "quality", "build_cache", "review_votes", "verification", "verified", "cleanup", "telemetry", "resumable", "resume_count")
    result = {key: report[key] for key in fields if key in report}
    samples = []
    for sample in report.get("resource_samples") or []:
        if isinstance(sample, dict):
            values = {k: sample[k] for k in ("cpu_usec", "memory_peak_bytes")
                      if type(sample.get(k)) is int and sample[k] >= 0}
            if values:
                samples.append(values)
    if samples:
        result["resource_samples"] = samples
    result["steps"] = [{k: step[k] for k in ("action", "status", "at_ms", "duration_ms", "attempt") if k in step}
                       for step in report.get("steps", [])]
    return result


def completion(report, timeout, *, operation=False):
    """Classify work separately from HTTP success and never imply a resubmit."""
    status = report.get("status")
    if status in ("queued", "running", "waiting", "cancellation_requested"):
        return ("pending" if timeout == 0 else "timed_out", 2)
    if status not in ("completed", "failed", "cancelled"):
        return "unknown", 2
    if report.get("verification") is True:
        if report.get("cleanup") != "clear":
            return "cleanup_required", 2
        if status == "completed" and report.get("verified") is not True:
            return "verification_failed", 1
    if (not operation and status == "completed" and report.get("cleanup") == "retained"
            and report.get("verified") is not False and isinstance(report.get("session"), dict)
            and report["session"].get("id")):
        return "session_retained", 0
    if not operation and report.get("cleanup") != "clear":
        return "cleanup_required", 2
    if status == "completed" and report.get("verified") is False:
        return "verification_failed", 1
    return status, int(status != "completed")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("name", nargs="?", help="unique lowercase job name")
    action = parser.add_mutually_exclusive_group()
    action.add_argument("--verification-preflight", action="store_true",
                        help="read a verification reference from stdin and check readiness only")
    parser.add_argument("--headroom", action="store_true", help="check the approved capacity profile during verification preflight")
    action.add_argument("--tasks", nargs="?", const="all", metavar="TASK", help="print all tasks or one named task offline")
    action.add_argument("--preflight", action="store_true", help="check caller and runtime prerequisites without submitting work")
    action.add_argument("--discover", action="store_true", help="list approved pipelines and device limits")
    action.add_argument("--runtime-history", action="store_true", help="read caller runtime sample counts, means and p95")
    action.add_argument("--summary", action="store_true", help="read a lifecycle snapshot without inputs or outputs")
    action.add_argument("--evidence", action="store_true", help="collect all four parts of a verified change for private verification")
    action.add_argument("--artifact", choices=("manifest", "files", "patch", "sbom"))
    action.add_argument("--publish", metavar="PATCH_SHA256", help="request an authorized branch or draft PR")
    action.add_argument("--close-session", action="store_true", help="close a retained session by job name")
    action.add_argument("--recover", action="store_true", help="recheck an interrupted candidate, if available")
    action.add_argument("--resume", action="store_true", help="read an existing job without submitting")
    action.add_argument("--receipt", action="store_true",
                        help="verify a stored private check receipt against version, base and head on stdin")
    action.add_argument("--feedback", action="store_true", help="read coarse feedback for a failed private check")
    action.add_argument("--verification-resume", action="store_true",
                        help="read back a private check against its original reference on stdin")
    parser.add_argument("--wait", type=int, default=900, help="seconds to poll, zero returns immediately")
    args = parser.parse_args()
    if args.wait < 0:
        parser.error("wait must be nonnegative")
    if args.headroom and not args.verification_preflight:
        parser.error("--headroom requires --verification-preflight")
    inspect = args.runtime_history or args.discover or args.tasks is not None or args.preflight or args.verification_preflight
    if inspect == (args.name is not None):
        parser.error("supply a job name unless using --discover, --preflight or --tasks")
    if args.tasks is not None:
        index = tasks()
        if args.tasks != "all":
            if args.tasks not in index:
                parser.error("choose a task from " + ", ".join(index))
            index = index[args.tasks]
        print(json.dumps(index, indent=2, ensure_ascii=False))
        return 0
    try:
        device = Device.from_env()
        if args.verification_preflight:
            result = verification_preflight(device, json.load(sys.stdin), args.headroom)
            print(json.dumps(result))
            return 0 if result["ready"] else 2
        if args.preflight:
            result = preflight(device)
            print(json.dumps(result))
            return 2 if result["blocked"] else 0
        if args.discover:
            print(json.dumps(device.call("factory.discover")))
            return 0
        if args.runtime_history:
            print(json.dumps(runtime_history(device)))
            return 0
        if args.receipt:
            expected = json.load(sys.stdin)
            if not isinstance(expected, dict) or set(expected) != {"version", "base", "head"}:
                raise ValueError("supply version, base and head")
            result = verification_receipt(device, args.name, **expected)
            print(json.dumps(result))
            return 0 if result["outcome"] == "pass" else 2
        if args.feedback:
            print(json.dumps(verification_feedback(device, args.name)))
            return 0
        if args.summary:
            report = device.call("factory.status", target=args.name)
            if not isinstance(report, dict) or report.get("name") != args.name:
                raise RuntimeError("unexpected job")
            outcome, code = completion(report, 0)
            print(json.dumps(dict(summary(report), outcome=outcome)))
            return code
        if args.evidence:
            print(json.dumps(collect_evidence(device, args.name)))
            return 0
        if args.artifact or args.publish is not None:
            method = "factory.artifacts" if args.artifact else "factory.publish"
            print(json.dumps(device.call(method, target=args.name, text=args.artifact or args.publish)))
            return 0
        if args.close_session:
            report = device.call("factory.cancel", target=args.name, text="session")
            if report.get("name") != args.name or report.get("cleanup") != "clear":
                raise RuntimeError("session removal unconfirmed")
            print(json.dumps({"name": args.name, "cleanup": "clear", "outcome": "session_closed"}))
            return 0
        if args.recover:
            device.call("factory.resume", target=args.name)
        job = None if args.resume or args.recover else json.load(sys.stdin)
        if job is None and not (args.resume or args.recover):
            raise ValueError("expected a JSON object")
        if args.verification_resume:
            report = verification_resume(device, args.name, job, args.wait)
        else:
            report = run(device, args.name, job, args.wait)
    except (OSError, http.client.HTTPException, ValueError, KeyError, RuntimeError) as exc:
        if inspect:
            print(json.dumps({"error": "verification_unavailable" if args.verification_preflight else str(exc)}), file=sys.stderr)
            return 2
        print(json.dumps({"name": args.name, "outcome": "unknown", "error": str(exc), "next": "check factory.status before retrying"}),
              file=sys.stderr)
        return 2
    outcome, code = completion(report, args.wait)
    print(json.dumps(dict(report, outcome=outcome)))
    return code


if __name__ == "__main__":
    sys.exit(main())
