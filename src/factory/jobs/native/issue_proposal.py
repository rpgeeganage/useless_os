"""Propose one bounded objective for an exact issue revision without starting it."""
import tempfile

from driver import Refuse, fields, role
from examples.factory import issue


class Capture:
    """Answer the existing issue route from device observations and keep its objective."""

    def __init__(self, extra):
        self.extra = extra
        self.sent = None

    def call(self, action, target=None, text=None):
        import json
        info = self.extra["program"]
        if action == "factory.negotiate":
            return {**info, "simulation": True, "plan": {"delivery": False}} if text else info
        if action == "factory.discover":
            return {"pipelines": self.extra["pipelines"]}
        if action == "factory.objective":
            self.sent = (target, json.loads(text))
            return {"name": target, "program": info["program"], "status": "waiting"}
        raise RuntimeError(action)


def derive(ctx, number):
    data, remote = ctx["data"], ctx["extra"]["remote"]
    ticket = ((remote or {}).get("issues") or {}).get(str(number))
    if not isinstance(ticket, dict):
        raise Refuse("issue_unavailable")
    if not isinstance(ctx["extra"]["program"], dict):
        raise Refuse("program_unavailable")
    device = Capture(ctx["extra"])
    with tempfile.TemporaryDirectory() as journal:
        try:
            issue.objective(device, data["program"], ticket, number, repo=data["repo"], journal=journal,
                            isolation=data["isolation"], max_seconds=data["max_seconds"])
        except (ValueError, RuntimeError):
            raise Refuse("issue_rejected") from None
    key, body = device.sent
    return ticket["updated_at"], key, body


def view(ctx, key):
    entry = ctx["state"].get("objectives", {}).get(key)
    if entry is None or entry["caller"] != ctx["caller"]:
        raise Refuse("objective_unavailable")
    try:
        revision, current, _ = derive(ctx, entry["number"])
        fresh = current == key and revision == entry["revision"]
    except Refuse:
        fresh = False
    progress = ctx["extra"]["progress"].get(key)
    state = "proposed" if fresh else "stale"
    if progress:
        state = progress
    return {"objective": key, "number": entry["number"], "revision": entry["revision"], "state": state,
            "check_needed": state == "proposed", "started": bool(progress),
            "deploy": False, "publish": False,
            "next": "factory.objective" if state == "proposed" else ("factory.progress" if progress else "none"),
            "request": entry["request"] if state == "proposed" else None}


def handle(ctx):
    fields(ctx["data"], ("repo", "program", "isolation", "max_seconds"))
    op, given = ctx["op"], ctx["input"]
    if op == "ready":
        blocked = []
        if "proposer" not in ctx["roles"]:
            blocked.append("role_required")
        if not isinstance(ctx["extra"]["remote"], dict):
            blocked.append("remote_unavailable")
        program = ctx["extra"]["program"]
        if not isinstance(program, dict) or program.get("ready") is not True:
            blocked.append("program_unavailable")
        return {"blocked": blocked}
    role(ctx, "proposer")
    if op == "status":
        fields(given, ("objective",))
        if not isinstance(given["objective"], str):
            raise Refuse("invalid_workflow_request")
        return view(ctx, given["objective"])
    fields(given, ("number", "revision"))
    number, revision = given["number"], given["revision"]
    if type(number) is not int or not 0 < number < 10**9 or not isinstance(revision, str) or len(revision) > 64:
        raise Refuse("invalid_workflow_request")
    observed, key, body = derive(ctx, number)
    if observed != revision:
        raise Refuse("stale_revision")
    objectives = ctx["state"].setdefault("objectives", {})
    for other, entry in objectives.items():
        if entry["number"] == number and other != key:
            raise Refuse("objective_binding_changed")
    if key not in objectives:
        if len(objectives) >= 64:
            raise Refuse("workflow_limit")
        objectives[key] = {"number": number, "revision": revision, "caller": ctx["caller"], "request": body}
        ctx["effects"].append({"kind": "simulate_objective", "request": body})
    return view(ctx, key)
