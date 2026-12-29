"""Report read-only capacity and a saved edge exercise."""
from driver import Refuse, fields, role
from scripts import runtime_conformance as edge


def unknown(value):
    return "unknown" if value is None else value


def summary(data, extra):
    if extra["edge"] is None:
        return {"state": "missing", "evidence_source": "unknown", "architecture": "unknown",
                "restart": "unknown", "cleanup": "unknown", "signature_readback": "unknown",
                "blocked": ["edge_record_missing"]}
    try:
        report = edge.edge_validate(extra["edge"], data["device"], data["runtime_sha256"])
    except ValueError:
        raise Refuse("invalid_edge_record") from None
    record = report["record"]
    identity, capacity = record["identity"] or {}, record["capacity"] or {}
    restart, readback = record["restart"] or {}, record["readback"] or {}
    blocked = list(report["blocked"])
    signature = extra["signature"]
    if report["simulated"]:
        signature = "simulated" if signature == "unknown" else signature
    elif signature != "verified":
        blocked.append("signature_" + signature)
    if {"device_mismatch", "readback_device_mismatch"} & set(blocked):
        return {"state": "blocked", "evidence_source": report["source"], "architecture": "unknown",
                "restart": "unknown", "cleanup": "unknown", "signature_readback": "unknown",
                "blocked": blocked}
    return {"state": "blocked" if blocked else report["qualification"],
            "evidence_source": report["source"], "simulated": report["simulated"],
            "architecture": unknown(identity.get("arch")),
            "capacity": {key: unknown(capacity.get(key)) for key in edge.EDGE_FIELDS["capacity"]},
            "restart": "unknown" if "restart_missing" in blocked else dict(restart),
            "cleanup": unknown(readback.get("cleanup")),
            "signature_readback": signature,
            "resubmissions": unknown(readback.get("resubmissions")),
            "blocked": blocked}


def handle(ctx):
    data = fields(ctx["data"], ("request", "profile_sha256", "device", "runtime_sha256"), ("verifier_key",))
    if not (isinstance(data["device"], str) and edge.EDGE_ID.fullmatch(data["device"])
            and isinstance(data["runtime_sha256"], str) and edge.EDGE_DIGEST.fullmatch(data["runtime_sha256"])):
        raise Refuse("invalid_workflow_request")
    extra = ctx["extra"]
    capacity = extra["capacity"]
    op = ctx["op"]
    if op == "ready":
        return {"blocked": capacity["blocked"] if "reader" in ctx["roles"] else ["role_required"]}
    role(ctx, "reader")
    fields(ctx["input"])
    common = {"request": capacity["request"], "profile": capacity["profile"],
              "allocations": 0, "worker_starts": 0, "hardware_qualified": False,
              "physical_drill": "owner_action", "off_device_transfer": False}
    if op == "capacity":
        headroom = capacity["headroom"]
        measured = {key: unknown(value) for key, value in headroom["measured"].items()}
        return {**common, "fits": not capacity["blocked"], "blocked": capacity["blocked"],
                "measured": measured,
                **{key: headroom.get(key, {"measured": None, "required": None, "state": "unknown"})
                   for key in ("memory", "cpu", "disk")},
                "runtime": headroom["runtime"],
                "next": "factory.onboard private-check" if not capacity["blocked"] else "owner resolves capacity"}
    view = summary(data, extra)
    if capacity["profile"] is None:
        view["blocked"] = ["verification_profile_unavailable", *view["blocked"]]
        view["state"] = "blocked"
    return {**common, **view, "next": "owner reviews the edge evidence"}
