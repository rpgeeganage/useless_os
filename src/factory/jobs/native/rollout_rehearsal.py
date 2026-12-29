"""Inspect rollout readiness and rehearse one change in disposable state."""
import re

from driver import Refuse, fields, role


def states(ctx):
    live = ctx["extra"]["live"]
    merge = live["merge"]
    return {"review_eligibility": ctx["extra"]["review"],
            "observed_merge": merge["observed_merge"], "merged_bytes": merge["merged_bytes"],
            "revision_verified": merge["revision_verified"], "rollout_authorized": merge["rollout_authorized"],
            "health": live["health"], "canary": live["canary"], "rollback_target": live["rollback_target"]}


def blockers(ctx):
    s = states(ctx)
    wanted = {"observed_merge": "present", "merged_bytes": "present", "revision_verified": "verified",
              "rollout_authorized": "present", "health": "observed", "rollback_target": "known"}
    found = [key for key, value in wanted.items() if s[key] != value]
    if not ctx["extra"]["live"]["rollout_allowed"]:
        found.append("rollout_policy")
    return found


def rehearsal(ctx):
    mine = ctx["state"].get(ctx["caller"])
    live = ctx["extra"]["live"]["generation"]
    if mine is None or mine["base"] != live or mine["record"] != ctx["record"]:
        return {"base": live, "record": ctx["record"], "generation": live, "candidate": None,
                "transitions": [], "rollbacks": 0, "state": "idle"}
    return mine


def view(ctx):
    r = rehearsal(ctx)
    found = blockers(ctx)
    return {"program": ctx["data"]["program"], "generation": ctx["extra"]["live"]["generation"],
            "states": states(ctx), "blocked": found,
            "rehearsal": {"simulated": True, "state": r["state"], "generation": r["generation"],
                          "transitions": len(r["transitions"]), "rollbacks": r["rollbacks"]},
            "external_effects": 0,
            "next": "observe" if r["state"] == "canary" else ("resolve blocked states" if found else "rehearse")}


def sample(ctx, revision):
    seen = (ctx["extra"]["remote"] or {}).get("sample")
    if (not isinstance(seen, dict) or seen.get("revision") != revision or type(seen.get("at")) is not int
            or type(seen.get("healthy")) is not bool or not 0 <= ctx["now"] - seen["at"] <= ctx["data"]["max_age"]):
        raise Refuse("sample_required")
    return seen


def handle(ctx):
    data = fields(ctx["data"], ("program", "max_age"), ("eligibility", "objective", "proposed"))
    op, given = ctx["op"], ctx["input"]
    if op == "ready":
        return {"blocked": [] if "rehearser" in ctx["roles"] else ["role_required"]}
    role(ctx, "rehearser")
    if op == "status":
        fields(given)
        return view(ctx)
    r = rehearsal(ctx)
    if op == "rehearse":
        fields(given, ("generation", "revision", "archive_sha256"))
        if not (isinstance(given["revision"], str) and re.fullmatch("[0-9a-f]{40}", given["revision"])
                and isinstance(given["archive_sha256"], str) and re.fullmatch("[0-9a-f]{64}", given["archive_sha256"])):
            raise Refuse("invalid_workflow_request")
        if given["generation"] is None or given["generation"] != r["generation"]:
            raise Refuse("release_changed")
        if r["state"] == "canary":
            raise Refuse("rollout_in_progress")
        found = blockers(ctx)
        if found:
            raise Refuse("blocked_" + found[0])
        merge = ctx["extra"]["live"]["merge"]
        if given["revision"] != merge["revision"] or given["archive_sha256"] != merge["archive_sha256"]:
            raise Refuse("content_changed")
        sample(ctx, given["revision"])
        r.update(state="canary", generation=ctx["operation"], candidate=given["revision"],
                 previous=given["generation"], transitions=r["transitions"] + [ctx["operation"]])
    elif op == "observe":
        fields(given, ("generation",))
        if given["generation"] != r["generation"]:
            raise Refuse("release_changed")
        if r["state"] != "canary":
            return view(ctx)
        seen = sample(ctx, r["candidate"])
        if seen["healthy"]:
            r["state"] = "promoted"
        else:
            r.update(state="rolled_back", rollbacks=r["rollbacks"] + 1)
        r.update(generation=ctx["operation"], candidate=None, transitions=r["transitions"] + [ctx["operation"]])
    if len(r["transitions"]) > 32:
        raise Refuse("workflow_limit")
    ctx["state"][ctx["caller"]] = r
    return view(ctx)
