"""Aggregate approved reviewer, agent and pilot records without identifiers."""
import json

from driver import Refuse, fields, role
from scripts import agent_comparison, pilot_summary, pr_trial

LIMIT = 1000


def rows(value):
    if not isinstance(value, list) or len(value) > LIMIT:
        raise Refuse("invalid_comparison")
    return value


def lines(value):
    return [json.dumps(row) for row in rows(value)]


def reviewer(body):
    fields(body, ("roster", "cases", "labels", "runs", "digest", "costs", "evidence"))
    roster = pr_trial.read_roster(lines(body["roster"]))
    cases = pr_trial.read_cases(lines(body["cases"]), roster)
    labels = pr_trial.read_labels(lines(body["labels"]), roster)
    runs = pr_trial.read_runs(lines(body["runs"]), roster, body["digest"])
    costs = pr_trial.read_review_costs(lines(body["costs"]), roster)
    result = pr_trial.reviewer(roster, cases, labels, runs, body["digest"], costs, body["evidence"])
    return {"sample": result["compared"], "denominator": result["adjudicated"],
            "uncertainty": result["unknown"] + result["unreviewed"] + result["incomplete_checks"], "result": result}


def agents(body):
    rows(body.get("attempts") if isinstance(body, dict) else None)
    result = agent_comparison.compare(body)
    alias = {name: f"agent-{i}" for i, name in enumerate(body["agents"], 1)}
    result["agents"] = {alias[k]: v for k, v in result["agents"].items()}
    result["pairs"]["only"] = {alias[k]: v for k, v in result["pairs"]["only"].items()}
    result["leader"] = alias.get(result["leader"])
    return {"sample": result["paired_tasks"], "denominator": result["tasks"],
            "uncertainty": result["tasks"] - result["paired_tasks"], "result": result}


def pilot(body):
    if not isinstance(body, dict):
        raise Refuse("invalid_comparison")
    rows(body.get("checks"))
    rows(body.get("weeks"))
    result = pilot_summary.summarize(body)
    if len(result["teams"]) > 16 or any(len(t["weeks"]) > 52 for t in result["teams"]):
        raise Refuse("invalid_comparison")
    totals = [t["total"] for t in result["teams"]]
    return {"sample": sum(t["attempted"] for t in totals), "denominator": sum(t["eligible"] for t in totals),
            "uncertainty": sum(t["unrun"] + t["inconclusive"] + t["unadjudicated_alerts"] for t in totals),
            "result": result}


KINDS = {"reviewer": reviewer, "agents": agents, "pilot": pilot}


def handle(ctx):
    data = fields(ctx["data"], (), tuple(KINDS))
    op = ctx["op"]
    if op == "ready":
        blocked = [] if data else ["no_records"]
        if "analyst" not in ctx["roles"]:
            blocked.append("role_required")
        return {"blocked": blocked}
    role(ctx, "analyst")
    fields(ctx["input"])
    if op not in data:
        raise Refuse("comparison_unavailable")
    try:
        out = KINDS[op](data[op])
    except Refuse:
        raise Refuse("invalid_comparison") from None
    except (pr_trial.TrialError, ValueError, TypeError, KeyError, AttributeError, OverflowError):
        raise Refuse("invalid_comparison") from None
    return {"kind": op, **out, "enables_model": False, "overrides_checks": False, "next": "report to the operator"}
