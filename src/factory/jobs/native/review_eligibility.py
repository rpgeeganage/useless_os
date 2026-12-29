"""Explain review eligibility from stored evidence. Grants no merge authority."""
from driver import Refuse, fields, role
from examples.factory import pr_check

NEXT = {
    "stale_revision": "request a check for the current revision",
    "verdict_required": "run a private check for this revision",
    "ci_missing": "wait for required CI",
    "ci_failed": "fix the failing CI",
    "review_missing": "ask an approved reviewer",
    "stale_review": "ask an approved reviewer to review this revision",
    "changes_requested": "address the requested changes",
    "expired_evidence": "refresh the expired evidence",
}


def handle(ctx):
    data = fields(ctx["data"], ("objective", "program", "approved", "binding", "policy"))
    extra, op, given = ctx["extra"], ctx["op"], ctx["input"]
    remote = extra["remote"]
    if op == "ready":
        blocked = [] if isinstance(remote, dict) else ["remote_unavailable"]
        if "reader" not in ctx["roles"]:
            blocked.append("role_required")
        return {"blocked": blocked}
    role(ctx, "reader")
    fields(given, ("objective", "revision"))
    if not all(isinstance(v, str) and len(v) <= 64 for v in given.values()):
        raise Refuse("invalid_workflow_request")
    operation = extra["operation"]
    if (given["objective"] != data["objective"] or operation["name"] != data["objective"]
            or operation["program"] != data["program"] or operation["action"] != "factory.objective"):
        raise Refuse("objective_unavailable")
    binding = data["binding"]
    if given["revision"] != binding["head"]:
        decision = {"decision": "not_ready", "reason": "stale_revision"}
    elif not isinstance(remote, dict) or not isinstance(remote.get("evidence"), dict):
        decision = {"decision": "not_ready", "reason": "uncertain_evidence"}
    else:
        packet = extra["receipt"].encode() if extra["receipt"] else None
        evidence = {**remote["evidence"], "receipt": packet}

        def verified(name, version, base, head, key, body):
            if (name, version, base, head, key, body) != (extra["job"], data["policy"]["version"], binding["base"],
                                                         binding["head"], data["policy"]["verifier_key"], packet):
                raise pr_check.Rejected("receipt")
            return {"signature_verified": True}

        decision = pr_check.review_eligibility(data["approved"], remote.get("installation"), binding, data["policy"],
                                               evidence, lambda: remote.get("pull"), ctx["now"], verified)
    ready = decision["decision"] == "ready_for_review"
    return {"objective": data["objective"], "base": binding["base"], "head": binding["head"],
            "decision": "ready_for_review" if ready else "not_ready", "reason": decision["reason"],
            "next": "hand to a human reviewer" if ready else NEXT.get(decision["reason"], "ask the operator"),
            "merge_authority": False, "deploy_authority": False, "writes": 0}
