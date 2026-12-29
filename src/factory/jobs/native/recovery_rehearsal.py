"""Run the scripted end-to-end recovery rehearsal in a disposable folder."""
import tempfile

from driver import Refuse, fields, role
from scripts import controller_smoke


def view(ctx):
    report = ctx["state"].get(ctx["caller"])
    if report is None:
        return {"state": "unrun", "simulated": True, "next": "run"}
    return report


def handle(ctx):
    data = fields(ctx["data"], ("scenario",))
    if data["scenario"] not in ("recovery", "missing-check"):
        raise Refuse("invalid_scenario")
    op = ctx["op"]
    if op == "ready":
        return {"blocked": [] if "rehearser" in ctx["roles"] else ["role_required"]}
    role(ctx, "rehearser")
    fields(ctx["input"])
    if op == "run" and ctx["caller"] not in ctx["state"]:
        with tempfile.TemporaryDirectory() as folder:
            report = controller_smoke.recovery_loop(folder, missing_check=data["scenario"] == "missing-check")
        ctx["state"][ctx["caller"]] = {
            "state": "completed", "simulated": True, "scenario": data["scenario"],
            "stages": [{"stage": s["stage"], "simulated": True} for s in report["stages"]],
            "blocked": report["blocked"], "counts": report["counts"],
            "lost_replies": len(report["lost_replies"]),
            "owner_actions": report["interventions"],
            "live_releases": 0, "physical_trials": 0, "next": "none"}
    return view(ctx)
