"""Summarize a stored host run and image inventory without touching the host."""
from driver import Refuse, fields
from scripts import check_verification_run, check_verifier_image


def assess(ctx):
    data = ctx["data"]
    run, manifest = data["run"], data["manifest"]
    missing = []
    try:
        checked = check_verification_run.validate(run, manifest)
    except check_verification_run.RecordError as error:
        checked = None
        missing.append(error.code)
    if checked and checked["limitation"] != "schema_only":
        missing.append(checked["limitation"])
    missing.extend(check_verifier_image.review(data["inventory"]))
    if ctx["extra"]["runtime"] is None or data["runtime"] != ctx["extra"]["runtime"]:
        missing.append("runtime_changed")
    if missing:
        return "blocked", missing
    if checked["simulated"]:
        return "simulated", ["independent_observation"]
    seen = data.get("observation")
    if seen is None:
        return "format_validated", ["independent_observation"]
    expected = {"observer", "image_id", "runtime", "isolation", "cleanup", "host_separation"}
    if (not isinstance(seen, dict) or set(seen) != expected or not isinstance(seen["observer"], str)
            or not seen["observer"] or seen["image_id"] != manifest["image_id"]
            or seen["runtime"] != data["runtime"] or seen["isolation"] is not True
            or seen["cleanup"] != "clear" or seen["host_separation"] is not True):
        return "blocked", ["observation_mismatch"]
    return "observed", []


def handle(ctx):
    fields(ctx["data"], ("run", "manifest", "inventory", "runtime"), ("observation",))
    state, missing = assess(ctx)
    if ctx["op"] == "ready":
        return {"blocked": [] if state == "observed" else ["host_evidence_" + state]}
    fields(ctx["input"])
    if "inspector" not in ctx["roles"]:
        if "caller" not in ctx["roles"]:
            raise Refuse("role_required")
        return {"ready": state == "observed"}
    return {"evidence": state, "ready": state == "observed", "missing": missing[:16],
            "next": "none" if state == "observed" else "owner supplies the missing host evidence",
            "live_operations": 0}
