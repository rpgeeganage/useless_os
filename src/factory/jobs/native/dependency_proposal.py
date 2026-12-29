"""Propose one approved dependency change and review an independent rescan."""
from driver import Refuse, fields, role
from examples.factory import maintenance


def evaluate(ctx, finding, recheck):
    data, extra = ctx["data"], ctx["extra"]
    scan = data["scan"]
    remote = extra["remote"] if isinstance(extra["remote"], dict) else {}
    rescan = remote.get("rescan") if recheck else None
    acceptance = remote.get("acceptance") if recheck else None
    result = maintenance.dependency_fix(None, {"wheels": extra["wheels"]}, data["requirements"], data["scanner"],
                                        scan, finding, rescan, acceptance, audited=extra["audited"])
    if "candidate_sha256" in result:
        if ctx["now"] - scan["scanned_at"] > data["max_age"] or scan["scanned_at"] > ctx["now"]:
            return {"status": "blocked", "reason": "stale_scan"}
        if recheck and result.get("reason") not in ("untrusted_rescan", "stale_rescan", "rescan_required"):
            if rescan["scanned_at"] > ctx["now"] or ctx["now"] - rescan["scanned_at"] > data["max_age"]:
                return {**result, "status": "blocked", "reason": "stale_rescan"}
    return result


def view(ctx):
    state = ctx["state"]
    if not state:
        return {"state": "empty", "check_needed": False, "release": False, "next": "propose"}
    if state["record"] != ctx["record"]:
        return {"state": "stale", "reason": "record_changed", "check_needed": False, "release": False,
                "next": "propose"}
    result = state["result"]
    reason = result.get("reason")
    check = reason in ("rescan_required", "acceptance_required")
    out = {"state": result["status"], "reason": reason, "finding": state["finding"],
           "check_needed": check, "release": False,
           "next": "recheck" if check else ("operator review" if result["status"] == "review_only" else "ask the operator")}
    for key in ("candidate_sha256", "updates", "binding_sha256"):
        if key in result and result["status"] in ("blocked", "review_only"):
            if key != "binding_sha256" or result["status"] == "review_only":
                out[key] = result[key]
    return out


def handle(ctx):
    data = fields(ctx["data"], ("requirements", "scanner", "scan", "max_age"))
    op, given = ctx["op"], ctx["input"]
    if op == "ready":
        blocked = [] if ctx["extra"]["audited"] else ["unapproved_inputs"]
        if "proposer" not in ctx["roles"]:
            blocked.append("role_required")
        return {"blocked": blocked}
    role(ctx, "proposer")
    if op == "status":
        fields(given)
        return view(ctx)
    if op == "propose":
        fields(given, ("finding",))
        finding = given["finding"]
        if not isinstance(finding, str) or not 0 < len(finding) <= 64:
            raise Refuse("invalid_workflow_request")
        result = evaluate(ctx, finding, False)
        if result.get("reason") != "rescan_required":
            raise Refuse(result.get("reason") or "proposal_refused")
        ctx["state"] = {"record": ctx["record"], "finding": finding, "result": result,
                        "candidate": result["candidate_sha256"]}
    elif op == "recheck":
        fields(given, ("candidate_sha256",))
        state = ctx["state"]
        if not state or state["record"] != ctx["record"]:
            raise Refuse("proposal_required")
        if given["candidate_sha256"] != state["candidate"]:
            raise Refuse("stale_revision")
        result = evaluate(ctx, state["finding"], True)
        if result.get("candidate_sha256") != state["candidate"]:
            raise Refuse(result.get("reason") or "scope_changed")
        state["result"] = result
    return view(ctx)
