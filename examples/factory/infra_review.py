#!/usr/bin/env python3
"""Review an already rendered deployment plan offline against an approved manifest."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import sys

FORMAT = "useless.os/rendered-plan/v1"
MAX_BYTES = 4 * 1024 * 1024
MAX_RESOURCES = 512
MAX_REASONS = 64
NAME = re.compile(r"[a-z0-9][a-z0-9._/-]{0,127}")
PRIVILEGE = re.compile(r"[a-z0-9][a-z0-9:._*-]{0,95}")
EXPOSURE = ("none", "internal", "public")
CAPACITY = ("cpu_millis", "memory_mib", "replicas")
RESOURCE = {"name", "kind", "capacity", "privileges", "exposure"}


class Refused(ValueError):
    pass


def _object(pairs):
    out = dict(pairs)
    if len(out) != len(pairs):
        raise Refused("duplicate_field")
    return out


def _constant(_):
    raise Refused("unsupported_format")


def _load(raw, code):
    if not isinstance(raw, (bytes, bytearray)) or len(raw) > MAX_BYTES:
        raise Refused(code)
    try:
        value = json.loads(raw, object_pairs_hook=_object, parse_constant=_constant)
    except Refused:
        raise
    except (ValueError, RecursionError):
        raise Refused(code) from None
    if not isinstance(value, dict):
        raise Refused(code)
    return value


def _text(value, pattern=NAME):
    return isinstance(value, str) and pattern.fullmatch(value) is not None


def _unresolved(value):
    if value is None or value == {"unknown": True}:
        return True
    return isinstance(value, str) and ("${" in value or "{{" in value)


def _capacity(value, code, allow_unknown):
    if allow_unknown and _unresolved(value):
        return None
    if not isinstance(value, dict) or set(value) != set(CAPACITY):
        raise Refused(code)
    out = {}
    for key in CAPACITY:
        item = value[key]
        if allow_unknown and _unresolved(item):
            out[key] = None
        elif type(item) is int and 0 <= item <= 10 ** 12:
            out[key] = item
        else:
            raise Refused(code)
    return out


def _privileges(value, code):
    if not isinstance(value, list) or len(value) > 256 or not all(_text(v, PRIVILEGE) for v in value) \
            or len(set(value)) != len(value):
        raise Refused(code)
    return sorted(value)


def _resource(item, code, allow_unknown=True):
    if not isinstance(item, dict) or set(item) != RESOURCE or not _text(item["name"]) or not _text(item["kind"]):
        raise Refused(code)
    privileges, exposure = item["privileges"], item["exposure"]
    if allow_unknown and (_unresolved(privileges) or isinstance(privileges, list)
                          and any(_unresolved(p) for p in privileges)):
        privileges = None
    else:
        privileges = _privileges(privileges, code)
    if allow_unknown and _unresolved(exposure):
        exposure = None
    elif exposure not in EXPOSURE:
        raise Refused(code)
    return {"kind": item["kind"], "capacity": _capacity(item["capacity"], code, allow_unknown),
            "privileges": privileges, "exposure": exposure}


def parse_plan(raw):
    plan = _load(raw, "unsupported_format")
    if set(plan) != {"format", "resources"} or plan["format"] != FORMAT:
        raise Refused("unsupported_format")
    resources = plan["resources"]
    if not isinstance(resources, list) or len(resources) > MAX_RESOURCES:
        raise Refused("unsupported_format")
    parsed = {}
    for item in resources:
        facts = _resource(item, "unsupported_format")
        if item["name"] in parsed:
            raise Refused("duplicate_resource")
        parsed[item["name"]] = facts
    return parsed


def parse_manifest(raw):
    code = "invalid_manifest"
    manifest = _load(raw, code)
    if set(manifest) != {"schema", "baseline_sha256", "resources", "removals"} or manifest["schema"] != 1:
        raise Refused(code)
    base, resources, removals = manifest["baseline_sha256"], manifest["resources"], manifest["removals"]
    if not isinstance(base, str) or not re.fullmatch("[0-9a-f]{64}", base):
        raise Refused(code)
    if not isinstance(resources, dict) or len(resources) > MAX_RESOURCES:
        raise Refused(code)
    if not isinstance(removals, list) or not all(_text(r) and r in resources for r in removals):
        raise Refused(code)
    limits = {}
    for name, limit in resources.items():
        if not isinstance(limit, dict) or set(limit) != RESOURCE - {"name"}:
            raise Refused(code)
        limits[name] = _resource({"name": name, **limit}, code, allow_unknown=False)
    return base, limits, set(removals)


def _resolved(facts):
    return (facts["capacity"] is not None and None not in facts["capacity"].values()
            and facts["privileges"] is not None and facts["exposure"] is not None)


def review(baseline, candidate, manifest):
    hashes = {key: hashlib.sha256(raw).hexdigest() if isinstance(raw, (bytes, bytearray)) else None
              for key, raw in (("baseline", baseline), ("candidate", candidate), ("manifest", manifest))}
    report = {"artifacts": hashes, "write_authority": False, "effects": 0}
    try:
        pinned, limits, removals = parse_manifest(manifest)
        if pinned != hashes["baseline"]:
            raise Refused("baseline_mismatch")
        before, after = parse_plan(baseline), parse_plan(candidate)
        if not all(_resolved(f) for f in before.values()):
            raise Refused("unresolved_baseline")
    except Refused as exc:
        return {**report, "decision": "refused", "refusal": str(exc), "changes": None, "unknown": None,
                "reasons": [], "omitted_reasons": 0}

    reasons, unknown, changes = [], 0, 0

    def flag(name, reason, rank="review"):
        reasons.append({"resource": name, "reason": reason, "severity": rank})

    for name in sorted(before.keys() - after.keys()):
        changes += 1
        if name in removals:
            flag(name, "approved_removal", "info")
        else:
            flag(name, "unexpected_removal", "block")
    for name in sorted(after):
        new, old, limit = after[name], before.get(name), limits.get(name)
        if new != old:
            changes += 1
        if limit is None:
            flag(name, "unapproved_resource", "block")
            continue
        if new["kind"] != limit["kind"] or (old and new["kind"] != old["kind"]):
            flag(name, "kind_changed", "block")
            continue
        fields = {
            "capacity": new["capacity"] if new["capacity"] is not None and None not in new["capacity"].values() else None,
            "privileges": new["privileges"], "exposure": new["exposure"],
        }
        for field, value in fields.items():
            if value is None:
                unknown += 1
                flag(name, "unknown_" + field)
        if new["capacity"] is not None and any(
                v is not None and v > limit["capacity"][k] for k, v in new["capacity"].items()):
            flag(name, "capacity_over_limit", "block")
        if new["privileges"] is not None:
            granted = set(new["privileges"])
            if granted - set(limit["privileges"]):
                flag(name, "unapproved_privilege", "block")
            elif old and granted - set(old["privileges"]):
                flag(name, "new_privilege")
            elif not old and granted:
                flag(name, "new_privilege")
        if new["exposure"] is not None:
            level = EXPOSURE.index(new["exposure"])
            if level > EXPOSURE.index(limit["exposure"]):
                flag(name, "exposure_over_limit", "block")
            elif (old and new["exposure"] != old["exposure"]) or (not old and level):
                flag(name, "exposure_changed")
        if not old:
            flag(name, "new_resource")

    severities = {r["severity"] for r in reasons}
    order = {"block": 0, "review": 1, "info": 2}
    reasons.sort(key=lambda r: (order[r["severity"]], r["resource"], r["reason"]))
    decision = ("blocked" if "block" in severities else "needs_review" if "review" in severities
                else "within_manifest" if changes else "unchanged")
    return {**report, "decision": decision, "refusal": None, "changes": changes, "unknown": unknown,
            "reasons": reasons[:MAX_REASONS], "omitted_reasons": max(0, len(reasons) - MAX_REASONS)}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("baseline", "candidate", "manifest"):
        parser.add_argument(key, type=Path)
    args = parser.parse_args(argv)
    try:
        inputs = []
        for key in ("baseline", "candidate", "manifest"):
            with getattr(args, key).open("rb") as handle:
                inputs.append(handle.read(MAX_BYTES + 1))
    except OSError:
        print(json.dumps({"error": "unreadable_input", "write_authority": False}), file=sys.stderr)
        return 2
    report = review(*inputs)
    print(json.dumps(report, sort_keys=True))
    return 0 if report["decision"] in ("unchanged", "within_manifest") else 1


if __name__ == "__main__":
    sys.exit(main())
