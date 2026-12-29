"""Review pinned rendered plans as data and report only bounded public facts."""
from pathlib import Path

from driver import fields, role
from examples.factory import infra_review

MAX_REASONS = 32
NEXT = {
    "unchanged": "reviewer confirms no change is needed",
    "within_manifest": "reviewer decides whether to approve the change outside this task",
    "needs_review": "reviewer inspects the flagged changes",
    "blocked": "owner corrects the candidate plan",
    "refused": "owner replaces the refused inputs",
}


def owned(owners, names):
    if not isinstance(owners, dict) or len(owners) > infra_review.MAX_RESOURCES * 2:
        return False
    return all(isinstance(owners.get(name), str) and infra_review.NAME.fullmatch(owners[name]) for name in names)


def handle(ctx):
    data = fields(ctx["data"], ("baseline_sha256", "candidate_sha256", "manifest_sha256", "owners"))
    op = ctx["op"]
    if op != "ready":
        role(ctx, "reviewer")
        fields(ctx["input"])
    baseline, candidate, manifest = (Path("plans", part).read_bytes() for part in ("baseline", "candidate", "manifest"))
    report = infra_review.review(baseline, candidate, manifest)
    names = []
    if report["decision"] != "refused":
        _, limits, _ = infra_review.parse_manifest(manifest)
        names = sorted(set(infra_review.parse_plan(baseline)) | set(infra_review.parse_plan(candidate)) | set(limits))
        if not owned(data["owners"], names):
            report.update(decision="refused", refusal="ambiguous_ownership", changes=None, unknown=None,
                          reasons=[], omitted_reasons=0)
    if op == "ready":
        if "reviewer" not in ctx["roles"]:
            return {"blocked": ["role_required"]}
        return {"blocked": [report["refusal"]] if report["refusal"] else []}
    alias = {name: f"resource-{index + 1}" for index, name in enumerate(names)}
    reasons = [{"resource": alias[r["resource"]], "reason": r["reason"], "severity": r["severity"]}
               for r in report["reasons"][:MAX_REASONS]]
    return {"decision": report["decision"], "refusal": report["refusal"], "artifacts": report["artifacts"],
            "write_authority": False, "effects": 0, "changes": report["changes"], "unresolved": report["unknown"],
            "reasons": reasons, "omitted_reasons": report["omitted_reasons"] + len(report["reasons"]) - len(reasons),
            "next": NEXT[report["decision"]]}
