"""Author a private check draft and bind an independent review to it."""
import hashlib
import json

from driver import Refuse, fields, role
from examples.factory import acceptance


def binding(ctx, state):
    template = ctx["data"]["template"]
    body = [state["draft"]["digest"], template["base"], template["head"], template["version"],
            ctx["policy"], ctx["record"]]
    return hashlib.sha256(json.dumps(body).encode()).hexdigest()


def current(ctx, state):
    status = state.get("status", "empty")
    if status == "approved" and (state.get("binding") != binding(ctx, state) or ctx["now"] > state["expires"]):
        return "stale"
    return status


def view(ctx, state):
    status = current(ctx, state)
    if "builder" in ctx["roles"] and not {"author", "reviewer"} & set(ctx["roles"]):
        projected = acceptance.builder_view(state.get("draft") or {})
        return {"draft": ctx["ref"], "state": status, "seconds": projected["seconds"],
                "rejections": projected["rejections"],
                "next": "private-check" if status == "approved" else "wait for an independent reviewer"}
    result = {"draft": ctx["ref"], "state": status,
              "seconds": (state.get("draft") or {}).get("seconds", 0),
              "rejections": (state.get("draft") or {}).get("rejections", 0),
              "next": {"empty": "propose", "drafted": "request-review", "review": "decide",
                       "approved": "withdraw", "rejected": "propose", "withdrawn": "none",
                       "stale": "withdraw"}[status]}
    if status in ("review", "approved"):
        result["binding"] = state["binding"]
    if "reviewer" in ctx["roles"] and status == "review":
        result["cases"] = state["draft"]["cases"]
    if status == "approved":
        template = ctx["data"]["template"]
        result["check"] = {"verification": template["id"], "version": template["version"], "isolation": "container"}
    return result


def handle(ctx):
    data = fields(ctx["data"], ("template", "ticket", "review_seconds"), ("fixture",))
    template = acceptance._template(data["template"])
    state, op, given = ctx["state"], ctx["op"], ctx["input"]
    status = current(ctx, state)
    if op == "ready":
        return {"blocked": ["withdrawn"] if status == "withdrawn" else []}
    if op == "status":
        fields(given)
        return view(ctx, state)
    if status == "withdrawn":
        raise Refuse("withdrawn")
    if op == "propose":
        role(ctx, "author")
        fields(given, ("seconds",), ("cases", "fixture"))
        if status not in ("empty", "drafted", "rejected"):
            raise Refuse("draft_locked")
        if ("cases" in given) == ("fixture" in given):
            raise Refuse("invalid_workflow_request")
        seconds = given["seconds"]
        if type(seconds) is not int or not 0 <= seconds <= 86400:
            raise Refuse("invalid_workflow_request")
        previous = state.get("draft") or {}
        try:
            if "fixture" in given:
                if given["fixture"] is not True or "fixture" not in data:
                    raise Refuse("fixture_unavailable")
                draft = acceptance.draft(data["ticket"], generator=lambda *_: data["fixture"], seconds=seconds)
            else:
                draft = acceptance.draft(data["ticket"], manual=given["cases"], seconds=seconds)
        except acceptance.Rejected:
            raise Refuse("invalid_draft") from None
        draft.pop("prompt")
        draft["seconds"] += previous.get("seconds", 0)
        draft["rejections"] = previous.get("rejections", 0)
        ctx["state"] = {"status": "drafted", "author": ctx["caller"], "draft": draft}
    elif op == "request-review":
        role(ctx, "author", "builder")
        fields(given)
        if status != "drafted":
            raise Refuse("draft_unavailable")
        if not ctx["members"].get("reviewer"):
            raise Refuse("reviewer_unavailable")
        state.update(status="review", binding=binding(ctx, state), requested=ctx["now"])
    elif op == "decide":
        role(ctx, "reviewer")
        fields(given, ("binding", "decision"))
        if given["decision"] not in ("approve", "reject"):
            raise Refuse("invalid_workflow_request")
        if ctx["caller"] == state.get("author") or {"author", "builder"} & set(ctx["roles"]):
            raise Refuse("self_approval")
        if status != "review":
            raise Refuse("review_unavailable")
        if given["binding"] != state["binding"] or binding(ctx, state) != state["binding"]:
            raise Refuse("stale_review")
        if ctx["now"] - state["requested"] > data["review_seconds"]:
            raise Refuse("stale_review")
        if given["decision"] == "reject":
            state["draft"]["rejections"] += 1
            state["status"] = "rejected"
        else:
            approval = acceptance.approve(state["draft"], ctx["caller"], state["author"])
            spec = acceptance.export(state["draft"], approval, template, state["author"])
            spec.pop("active")
            state.update(status="approved", reviewer=ctx["caller"], expires=ctx["now"] + data["review_seconds"])
            ctx["effects"].append({"kind": "activate_check", "spec": spec, "expires": state["expires"]})
    elif op == "withdraw":
        role(ctx, "author", "reviewer")
        fields(given)
        if status == "empty":
            raise Refuse("draft_unavailable")
        ctx["effects"].append({"kind": "withdraw_check", "id": template["id"]})
        state["status"] = "withdrawn"
    return view(ctx, ctx["state"])
