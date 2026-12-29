"""Blind, freeze, replay and score one study with separated roles."""
import hashlib
import json
import re

from driver import Refuse, fields, role
from scripts import pr_trial, trial_replay

STAGES = {"blind": "author", "freeze": "author", "replay": "replayer", "replay-status": "replayer", "score": "scorer"}


def lines(rows):
    if not isinstance(rows, list) or len(rows) > 100:
        raise Refuse("invalid_study")
    return [json.dumps(row) for row in rows]


def trial(call, *args):
    try:
        return call(*args)
    except pr_trial.TrialError as error:
        raise Refuse(error.code) from None


def seal(ctx, name, value):
    ctx["effects"].append({"kind": "seal", "name": name, "value": value})
    ctx["extra"]["sealed"][name] = value


def view(ctx, study, entry):
    stage = entry["stage"]
    out = {"study": study, "stage": stage, "evidence": ctx["data"]["evidence"], "field_validation": False}
    roles = ctx["roles"]
    if "author" in roles:
        out["tickets"] = entry["blinded"]
        out["stage"] = "blinded" if stage == "blinded" else "frozen"
        out["next"] = "freeze" if stage == "blinded" else "none"
        if stage != "blinded":
            out["digest"] = entry["digest"]
        return out
    if stage != "blinded":
        out["digest"] = entry["digest"]
    if "replayer" in roles:
        out["replay"] = entry.get("replay")
        out["next"] = {"blinded": "wait for freeze", "frozen": "replay"}.get(stage, "none")
        return out
    out["score"] = entry.get("score")
    out["next"] = {"blinded": "wait for freeze", "frozen": "wait for replay", "replayed": "score"}.get(stage, "none")
    return out


def handle(ctx):
    data = fields(ctx["data"], ("evidence", "roster", "replays"))
    op, given = ctx["op"], ctx["input"]
    if data["evidence"] not in ("synthetic", "historical"):
        raise Refuse("invalid_study")
    roster = trial(pr_trial.read_roster, lines(data["roster"]))
    if not roster:
        raise Refuse("invalid_study")
    held = [name for name in ctx["roles"] if name in ("author", "replayer", "scorer")]
    if op == "ready":
        return {"blocked": [] if len(held) == 1 else ["role_required"]}
    if len(held) != 1:
        raise Refuse("role_required")
    if op in STAGES:
        role(ctx, STAGES[op])
    extra = {"freeze": ("cases",), "score": ("digest",), "replay": ("digest",)}.get(op, ())
    fields(given, ("study", *extra))
    study = given["study"]
    if not isinstance(study, str) or not re.fullmatch(r"[a-z0-9]{1,24}", study):
        raise Refuse("invalid_workflow_request")
    studies = ctx["state"].setdefault("studies", {})
    entry = studies.get(study)
    sealed = ctx["extra"]["sealed"]
    frozen_key = "frozen-" + study
    if op == "blind":
        if entry is not None:
            if entry["author"] != ctx["caller"]:
                raise Refuse("study_owned")
            return view(ctx, study, entry)
        if len(studies) >= 16:
            raise Refuse("workflow_limit")
        entry = studies[study] = {"stage": "blinded", "author": ctx["caller"], "record": ctx["record"],
                                  "blinded": pr_trial.blind_rows(roster)}
        return view(ctx, study, entry)
    if entry is None:
        raise Refuse("study_unavailable")
    if held[0] == "author" and entry["author"] != ctx["caller"]:
        raise Refuse("study_owned")
    if entry["record"] != ctx["record"]:
        raise Refuse("study_changed")
    if op in ("status", "replay-status"):
        return view(ctx, study, entry)
    if op == "freeze":
        cases = trial(pr_trial.read_cases, lines(given["cases"]), roster)
        report = pr_trial.freeze_report(cases)
        if entry["stage"] != "blinded":
            if entry["digest"] != report["digest"]:
                raise Refuse("digest_conflict")
            return view(ctx, study, entry)
        seal(ctx, frozen_key, {"cases": cases, "digest": report["digest"]})
        entry.update(stage="frozen", digest=report["digest"])
        return view(ctx, study, entry)
    if entry["stage"] == "blinded":
        raise Refuse("freeze_required")
    frozen = sealed.get(frozen_key)
    if not frozen or given["digest"] != entry["digest"] or frozen["digest"] != entry["digest"]:
        raise Refuse("digest_conflict")
    cases = trial(pr_trial.read_cases, lines(frozen["cases"]), roster)
    if pr_trial.freeze(cases) != entry["digest"]:
        raise Refuse("digest_conflict")
    digest = entry["digest"]
    if op == "replay":
        if entry["stage"] != "frozen":
            return view(ctx, study, entry)
        rows, reasons, attempts = [], {}, 0
        for case in cases:
            spec = data["replays"].get(case["id"])
            if case["status"] != "ready" or spec is None:
                reasons["unrun"] = reasons.get("unrun", 0) + 1
                continue
            fields(spec, ("spec", "adapter"))
            planned = trial_replay.plan({**spec["spec"], "cases": case["pairs"]})
            adapter = None
            control = spec["adapter"]
            if (data["evidence"] == "synthetic" and control in trial_replay.RefundControl.FIXES
                    and {**spec["spec"], "cases": case["pairs"]} == trial_replay.refund_spec()):
                adapter = trial_replay.RefundControl(control)
            result = trial_replay.execute(planned, adapter, live=True, ticket=case["id"], digest=digest)
            if result["status"] == "observed":
                rows.extend(result["rows"])
                attempts += len(result["created"])
            else:
                reasons[result["reason"]] = reasons.get(result["reason"], 0) + 1
        seal(ctx, "runs-" + study, {"rows": rows})
        entry.update(stage="replayed", replay={"observed": len(rows) // 2, "unrun": reasons, "attempts": attempts,
                                               "historical": "pending" if data["evidence"] == "historical" else None})
        return view(ctx, study, entry)
    if entry["stage"] == "scored":
        return view(ctx, study, entry)
    if entry["stage"] != "replayed":
        raise Refuse("replay_required")
    remote = (ctx["extra"]["remote"] or {}).get(study)
    if not isinstance(remote, dict):
        raise Refuse("labels_required")
    fields(remote, ("labels", "runs"))
    labels = trial(pr_trial.read_labels, lines(remote["labels"]), roster)
    runs = trial(pr_trial.read_runs, lines(sealed["runs-" + study]["rows"] + list(remote["runs"])), roster, digest)
    if {row["arm"] for row in runs} != set(pr_trial.ARMS):
        raise Refuse("missing_arm")
    result = trial(pr_trial.score, roster, cases, labels, runs, digest)
    result["incomplete"] = result["selected"] - result["complete_pairs"]
    result["attempts"] = entry["replay"]["attempts"]
    result["inputs_sha256"] = hashlib.sha256(json.dumps([labels, runs], sort_keys=True).encode()).hexdigest()
    entry.update(stage="scored", score=result)
    return view(ctx, study, entry)
