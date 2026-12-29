"""Drive one private pull request check against a recorded remote."""
import hashlib
import tempfile

from driver import ROOT, Refuse, fields, role
from examples.factory import pr_check


class Archives:
    def fetch(self, repo_id, revision, host, authorization):
        path = ROOT / "archives" / revision
        if not path.is_file():
            raise pr_check.Rejected("transport")
        return {"body": [path.read_bytes()]}


class Recorded(pr_check.RecordingChecks):
    def __init__(self, checks):
        super().__init__()
        self.checks = checks

    def lookup(self, identity):
        if identity in self.saved:
            return [self.saved[identity]]
        return self.checks.get(identity, [])

    def complete(self, body):
        self.saved.setdefault(body["external_id"], self.checks[body["external_id"]][0])
        return super().complete(body)


def bind(ctx, number):
    data, remote = ctx["data"], ctx["extra"]["remote"]
    if not isinstance(remote, dict):
        raise Refuse("remote_unavailable")
    seen = remote.get("observed_at")
    if type(seen) is not int or seen > ctx["now"] or ctx["now"] - seen > data["max_age"]:
        raise Refuse("stale_metadata")
    pull = (remote.get("pulls") or {}).get(str(number))
    if not isinstance(pull, dict) or pull.get("number") != number:
        raise Refuse("pull_unavailable")
    try:
        binding = pr_check.normalize(data["approved"], remote.get("installation"), pull)
        name = pr_check.job_name(binding)
    except pr_check.Rejected as error:
        raise Refuse("rejected_" + str(error)) from None
    return binding, name, pull


def view(ctx, binding, name):
    entry = ctx["state"].get("checks", {}).get(name)
    result = {"project": ctx["ref"], "number": binding["number"], "base": binding["base"],
              "head": binding["head"], "job": name, "transport": "recording"}
    if entry is None:
        return {**result, "state": "unchecked", "advisory": None, "next": "check"}
    if entry["binding"] != binding:
        raise Refuse("binding_conflict")
    if entry["caller"] != ctx["caller"]:
        raise Refuse("check_owned")
    observed = ctx["extra"]["jobs"].get(name, {"state": "pending"})
    state = observed["state"]
    advisory = entry.get("advisory")
    if advisory is not None and ctx["op"] != "report":
        recorded = (ctx["extra"]["remote"].get("checks") or {}).get(advisory["external_id"])
        if recorded != [advisory]:
            return {**result, "state": "contradictory", "advisory": None, "next": "ask the operator"}
    final = advisory is not None and advisory["status"] == "completed"
    if state in ("invalid", "unavailable"):
        following = "ask the operator"
    elif final:
        following = "none"
    else:
        following = "report"
    return {**result, "state": state, "advisory": advisory, "next": following}


def handle(ctx):
    data = fields(ctx["data"], ("approved", "template", "archives", "max_age"))
    approved, op, given = data["approved"], ctx["op"], ctx["input"]
    if op == "ready":
        blocked = [] if isinstance(ctx["extra"]["remote"], dict) else ["remote_unavailable"]
        if "checker" not in ctx["roles"]:
            blocked.append("role_required")
        return {"blocked": blocked}
    role(ctx, "checker")
    fields(given, ("number",))
    number = given["number"]
    if type(number) is not int or not 0 < number < 10**9:
        raise Refuse("invalid_workflow_request")
    binding, name, pull = bind(ctx, number)
    remote = ctx["extra"]["remote"]
    checks = ctx["state"].setdefault("checks", {})
    if op == "plan":
        plan = pr_check.dry_run({"host": pr_check.API_HOST, "repo_id": binding["repo_id"], "number": number})
        pinned = all(binding[side] in data["archives"] for side in ("base", "head"))
        return {**view(ctx, binding, name), "mode": plan["mode"], "calls": 0, "archives_approved": pinned}
    if op == "status":
        return view(ctx, binding, name)
    if op == "check":
        if name in checks:
            return view(ctx, binding, name)
        if len(checks) >= 64:
            raise Refuse("workflow_limit")
        template = dict(data["template"])
        if ctx["caller"] not in template.get("allowed_callers", []):
            raise Refuse("role_required")
        if template.get("isolation") != "container" or template.get("repo_id") != binding["repo_id"]:
            raise Refuse("invalid_template")
        digest = hashlib.sha256(f"{ctx['ref']}:{name}".encode()).hexdigest()[:16]
        template.update(id="pr-" + digest, change=number)
        for side in ("base", "head"):
            pin = data["archives"].get(binding[side])
            if pin is None:
                raise Refuse("archive_unapproved")
            template[side] = {"archive_sha256": pin}
        with tempfile.TemporaryDirectory() as home:
            try:
                spec = pr_check.stage(home, approved, remote["installation"], pull, template,
                                      Archives(), lambda: pull)
                spec.pop("repo")
                _, request = pr_check.request_for(binding, spec)
            except pr_check.Rejected as error:
                raise Refuse("rejected_" + str(error)) from None
        checks[name] = {"binding": binding, "request": request, "caller": ctx["caller"], "advisory": None}
        ctx["effects"].append({"kind": "submit_check", "job": name, "binding": binding, "spec": spec})
        return view(ctx, binding, name)
    if op == "report":
        current = view(ctx, binding, name)
        if current["state"] == "unchecked":
            raise Refuse("check_required")
        state = current["state"]
        if state not in ("pending", "pass", "fail", "inconclusive"):
            raise Refuse("receipt_" + state)
        entry = checks[name]
        cleanup = ctx["extra"]["jobs"][name].get("cleanup")
        decision = {"authenticated": True, "verified": state == "pass", "verdict": state, "cleanup": cleanup}
        recorded = remote.get("checks") or {}
        identity = pr_check.external_id(approved.get("app_id"), binding)
        found = recorded.get(identity, [])
        if not isinstance(found, list) or len(found) > 1:
            raise Refuse("contradictory_remote")
        previous = entry.get("advisory")
        if previous is not None and not found:
            raise Refuse("contradictory_remote")
        with tempfile.TemporaryDirectory() as home:
            try:
                public = pr_check.publish_check(Recorded(recorded), approved, remote["installation"],
                                                {"id": approved.get("app_id")}, binding, decision,
                                                lambda: pull, home)
            except pr_check.Rejected:
                raise Refuse("contradictory_remote") from None
        if previous is not None and previous["status"] == "completed" and previous != public:
            raise Refuse("contradictory_remote")
        entry["advisory"] = public
        ctx["effects"].append({"kind": "record_check", "binding": binding, "check": public})
        return view(ctx, binding, name)
    raise Refuse("invalid_workflow_request")
