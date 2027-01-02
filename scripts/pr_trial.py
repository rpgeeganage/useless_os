#!/usr/bin/env python3
"""Blind a synthetic trial roster and freeze private cases."""
import argparse
import hashlib
import json
import math
import os
import re
import sys

MAX_LINE_BYTES = 64 * 1024
MAX_LINES = 1000
MAX_TICKET = 4096
MAX_PAIR_BYTES = 1024
MAX_PAIRS = 12
ID_RE = re.compile(r"[a-z0-9-]{1,48}\Z")
REV_RE = re.compile(r"[0-9a-f]{40}\Z")
DIGEST_RE = re.compile(r"[0-9a-f]{64}\Z")
ROSTER_FIELDS = ("id", "repo", "base", "head", "ticket")
CASE_FIELDS = ("id", "status", "seconds", "pairs")
PAIR_FIELDS = ("input", "expect")
LABEL_FIELDS = ("id", "label", "corroborated")
RUN_FIELDS = ("id", "arm", "result", "digest")
PAIRED_FIELDS = ("id", "seed", "model", "budget", "evaluator", "arm", "result")
ARMS = ("ci", "review", "private")
PAIRED_ARMS = ("visible", "withheld")
RESULTS = ("pass", "flag", "unrun")
REVIEW_COST_FIELDS = ("id", "cost_micros", "seconds")
EVIDENCE = ("unspecified", "synthetic", "field")


class TrialError(Exception):
    def __init__(self, code, line):
        self.code = code
        self.line = line
        super().__init__(f"{code} line {line}")


class _DuplicateKey(Exception):
    pass


def _reject_constant(_value):
    raise ValueError("nonfinite")


def _object(pairs):
    keys = [key for key, _value in pairs]
    if len(keys) != len(set(keys)):
        raise _DuplicateKey
    return dict(pairs)


def _line_bytes(line):
    return len(line.encode("utf-8"))


def _parse_object(raw, line):
    try:
        value = json.loads(raw, object_pairs_hook=_object, parse_constant=_reject_constant)
    except _DuplicateKey:
        raise TrialError("duplicate_key", line) from None
    except (ValueError, json.JSONDecodeError, TypeError):
        raise TrialError("invalid_json", line) from None
    if not isinstance(value, dict):
        raise TrialError("invalid_json", line)
    return value


def _iter_objects(stream):
    for index, raw in enumerate(stream, start=1):
        if index > MAX_LINES:
            raise TrialError("too_many_lines", index)
        line = raw[:-1] if raw.endswith("\n") else raw
        if line.endswith("\r"):
            line = line[:-1]
        if _line_bytes(line) > MAX_LINE_BYTES:
            raise TrialError("line_too_long", index)
        if not line:
            raise TrialError("invalid_json", index)
        yield index, _parse_object(line, index)


def _require_fields(item, fields, line):
    extra = set(item) - set(fields)
    missing = set(fields) - set(item)
    if extra:
        raise TrialError("extra_field", line)
    if missing:
        raise TrialError("missing_field", line)


def _has_nul(value):
    if isinstance(value, str):
        return "\0" in value
    if isinstance(value, list):
        return any(_has_nul(item) for item in value)
    if isinstance(value, dict):
        return any(_has_nul(key) or _has_nul(item) for key, item in value.items())
    return False


def read_roster(stream):
    rows = []
    seen_ids = set()
    seen_pairs = set()
    for index, item in _iter_objects(stream):
        _require_fields(item, ROSTER_FIELDS, index)
        ident, repo, base, head, ticket = (item[name] for name in ROSTER_FIELDS)
        if _has_nul(item):
            raise TrialError("nul", index)
        if not isinstance(ident, str) or not ID_RE.fullmatch(ident):
            raise TrialError("invalid_id", index)
        if not isinstance(repo, str) or not ID_RE.fullmatch(repo):
            raise TrialError("invalid_repo", index)
        if not isinstance(base, str) or not REV_RE.fullmatch(base):
            raise TrialError("invalid_revision", index)
        if not isinstance(head, str) or not REV_RE.fullmatch(head):
            raise TrialError("invalid_revision", index)
        if base == head:
            raise TrialError("identical_revisions", index)
        if not isinstance(ticket, str) or not ticket.strip():
            raise TrialError("empty_ticket", index)
        if len(ticket) > MAX_TICKET:
            raise TrialError("invalid_ticket", index)
        if ident in seen_ids:
            raise TrialError("duplicate_id", index)
        pair = (repo, base, head)
        if pair in seen_pairs:
            raise TrialError("duplicate_pair", index)
        seen_ids.add(ident)
        seen_pairs.add(pair)
        rows.append({"id": ident, "repo": repo, "base": base, "head": head, "ticket": ticket})
    return rows


def _pair(item, line):
    if not isinstance(item, dict):
        raise TrialError("invalid_pair", line)
    _require_fields(item, PAIR_FIELDS, line)
    raw_in, expect = item["input"], item["expect"]
    if not isinstance(raw_in, str) or not isinstance(expect, str):
        raise TrialError("invalid_pair", line)
    if "\0" in raw_in or "\0" in expect:
        raise TrialError("nul", line)
    if _line_bytes(raw_in) > MAX_PAIR_BYTES or _line_bytes(expect) > MAX_PAIR_BYTES:
        raise TrialError("oversize_pair", line)
    if expect.endswith("\n") or expect.endswith("\r"):
        raise TrialError("trailing_expect", line)
    return {"input": raw_in, "expect": expect}


def read_cases(stream, roster):
    known = {row["id"] for row in roster}
    rows = []
    seen = set()
    for index, item in _iter_objects(stream):
        _require_fields(item, CASE_FIELDS, index)
        if _has_nul(item):
            raise TrialError("nul", index)
        ident, status, seconds, pairs = (item[name] for name in CASE_FIELDS)
        if not isinstance(ident, str) or not ID_RE.fullmatch(ident):
            raise TrialError("invalid_id", index)
        if ident not in known:
            raise TrialError("unknown_id", index)
        if ident in seen:
            raise TrialError("duplicate_id", index)
        if status not in ("ready", "cannot_author"):
            raise TrialError("invalid_status", index)
        if isinstance(seconds, bool) or not isinstance(seconds, int) or seconds < 0:
            raise TrialError("invalid_seconds", index)
        if not isinstance(pairs, list):
            raise TrialError("invalid_pairs", index)
        if status == "cannot_author":
            if pairs:
                raise TrialError("invalid_pairs", index)
            checked = []
        else:
            if not 1 <= len(pairs) <= MAX_PAIRS:
                raise TrialError("invalid_pairs", index)
            checked = [_pair(pair, index) for pair in pairs]
        seen.add(ident)
        rows.append({"id": ident, "status": status, "seconds": seconds, "pairs": checked})
    if seen != known:
        raise TrialError("missing_case", 0)
    return rows


def read_labels(stream, roster):
    known = {row["id"] for row in roster}
    rows = []
    seen = set()
    for index, item in _iter_objects(stream):
        _require_fields(item, LABEL_FIELDS, index)
        if _has_nul(item):
            raise TrialError("nul", index)
        ident, label, corroborated = (item[name] for name in LABEL_FIELDS)
        if not isinstance(ident, str) or not ID_RE.fullmatch(ident):
            raise TrialError("invalid_id", index)
        if ident not in known:
            raise TrialError("unknown_id", index)
        if ident in seen:
            raise TrialError("duplicate_id", index)
        if label not in ("defect", "clean", "unknown"):
            raise TrialError("invalid_label", index)
        if not isinstance(corroborated, bool):
            raise TrialError("invalid_corroboration", index)
        if label in ("defect", "clean") and corroborated is not True:
            raise TrialError("uncorroborated", index)
        if label == "unknown" and corroborated is not False:
            raise TrialError("contradictory_label", index)
        seen.add(ident)
        rows.append({"id": ident, "label": label, "corroborated": corroborated})
    if seen != known:
        raise TrialError("missing_label", 0)
    return rows


def read_runs(stream, roster, digest):
    if not isinstance(digest, str) or not DIGEST_RE.fullmatch(digest):
        raise TrialError("invalid_digest", 0)
    known = {row["id"] for row in roster}
    rows = []
    seen = set()
    for index, item in _iter_objects(stream):
        _require_fields(item, RUN_FIELDS, index)
        if _has_nul(item):
            raise TrialError("nul", index)
        ident, arm, result, row_digest = (item[name] for name in RUN_FIELDS)
        if not isinstance(ident, str) or not ID_RE.fullmatch(ident):
            raise TrialError("invalid_id", index)
        if ident not in known:
            raise TrialError("unknown_id", index)
        if arm not in ARMS:
            raise TrialError("invalid_arm", index)
        if result not in RESULTS:
            raise TrialError("invalid_result", index)
        if not isinstance(row_digest, str) or not DIGEST_RE.fullmatch(row_digest):
            raise TrialError("invalid_digest", index)
        if row_digest != digest:
            raise TrialError("stale_digest", index)
        key = (ident, arm)
        if key in seen:
            raise TrialError("duplicate_run", index)
        seen.add(key)
        rows.append({"id": ident, "arm": arm, "result": result, "digest": row_digest})
    return rows


def fill_unrun(roster, runs, digest, cases=()):
    present = {(row["id"], row["arm"]): row for row in runs}
    declined = {case["id"] for case in cases if case["status"] == "cannot_author"}
    filled = []
    for item in roster:
        for arm in ARMS:
            row = present.get((item["id"], arm))
            # A declined case has no private test, even if imported results disagree.
            if row is None or (arm == "private" and item["id"] in declined):
                filled.append({"id": item["id"], "arm": arm, "result": "unrun", "digest": digest})
            else:
                filled.append(row)
    return filled


def is_success(result):
    return result == "pass"


def _rank(values, percentile):
    if not values:
        return None
    ordered = sorted(values)
    rank = math.ceil(percentile * len(ordered))
    rank = min(max(rank, 1), len(ordered))
    return ordered[rank - 1]


def score(roster, cases, labels, runs, digest):
    if freeze(cases) != digest:
        raise TrialError("stale_digest", 0)
    filled = fill_unrun(roster, runs, digest, cases)
    by_case = {row["id"]: row for row in cases}
    by_label = {row["id"]: row for row in labels}
    by_run = {(row["id"], row["arm"]): row for row in filled}
    selected = len(roster)
    defects = sum(1 for row in labels if row["label"] == "defect" and row["corroborated"])
    controls = sum(1 for row in labels if row["label"] == "clean" and row["corroborated"])
    unknown = sum(1 for row in labels if row["label"] == "unknown")
    cannot_author = sum(1 for row in cases if row["status"] == "cannot_author")
    unrun = {arm: sum(1 for row in filled if row["arm"] == arm and row["result"] == "unrun") for arm in ARMS}
    ci_passes = sum(1 for row in filled if row["arm"] == "ci" and row["result"] == "pass")
    private_obs = 0
    complete_pairs = 0
    catches = 0
    false_alerts = 0
    reviewer_pairs = 0
    reviewer_agree = 0
    incomplete = False
    for item in roster:
        ident = item["id"]
        case = by_case[ident]
        label = by_label[ident]
        ci = by_run[(ident, "ci")]["result"]
        private = by_run[(ident, "private")]["result"]
        review = by_run[(ident, "review")]["result"]
        if private != "unrun":
            private_obs += 1
        if ci != "unrun" and private != "unrun":
            complete_pairs += 1
        if case["status"] == "ready" and (ci == "unrun" or private == "unrun"):
            incomplete = True
        if review != "unrun" and private != "unrun":
            reviewer_pairs += 1
            if review == private:
                reviewer_agree += 1
        if label["label"] == "defect" and label["corroborated"] and ci == "pass" and private == "flag":
            catches += 1
        if label["label"] == "clean" and label["corroborated"] and ci == "pass" and private == "flag":
            false_alerts += 1
    seconds = [row["seconds"] for row in cases]
    precision = None if catches + false_alerts == 0 else catches / (catches + false_alerts)
    time_ok = all(value < 900 for value in seconds) if seconds else False
    complete = (
        not incomplete
        and defects == 25
        and controls == 25
        and unknown == 0
        and ci_passes == 50
        and private_obs == 50
        and selected == 50
    )
    if not complete:
        screen = "incomplete"
    elif catches >= 5 and false_alerts <= 1 and time_ok:
        screen = "met"
    else:
        screen = "missed"
    return {
        "selected": selected,
        "defects": defects,
        "controls": controls,
        "unknown": unknown,
        "cannot_author": cannot_author,
        "unrun": unrun,
        "complete_pairs": complete_pairs,
        "coverage": None if selected == 0 else complete_pairs / selected,
        "catches": catches,
        "catch_denominator": defects,
        "false_alerts": false_alerts,
        "false_alert_denominator": controls,
        "precision": precision,
        "reviewer_pairs": reviewer_pairs,
        "reviewer_agree": reviewer_agree,
        "median_seconds": _rank(seconds, 0.5),
        "p90_seconds": _rank(seconds, 0.9),
        "max_seconds": max(seconds) if seconds else None,
        "time_ok": time_ok,
        "screen": screen,
        "secrecy_effect": None,
        "decision": None,
    }


def read_review_costs(stream, roster):
    known = {row["id"] for row in roster}
    costs = {}
    for index, item in _iter_objects(stream):
        _require_fields(item, REVIEW_COST_FIELDS, index)
        ident = item["id"]
        if not isinstance(ident, str) or not ID_RE.fullmatch(ident):
            raise TrialError("invalid_id", index)
        if ident not in known:
            raise TrialError("unknown_id", index)
        if ident in costs:
            raise TrialError("duplicate_id", index)
        for name in ("cost_micros", "seconds"):
            value = item[name]
            if value is not None and (isinstance(value, bool) or not isinstance(value, int) or value < 0):
                raise TrialError("invalid_" + name, index)
        costs[ident] = {"cost_micros": item["cost_micros"], "seconds": item["seconds"]}
    return costs


def combined_verdict(ci, private, review):
    # A reviewer vote can add a flag but never clears a deterministic failure.
    if "flag" in (ci, private):
        return "flag"
    if ci != "pass" or private != "pass":
        return "unrun"
    return "flag" if review == "flag" else "pass"


def reviewer(roster, cases, labels, runs, digest, costs=None, evidence="unspecified"):
    if freeze(cases) != digest:
        raise TrialError("stale_digest", 0)
    if evidence not in EVIDENCE:
        raise TrialError("invalid_evidence", 0)
    costs = costs or {}
    by_label = {row["id"]: row for row in labels}
    by_run = {(row["id"], row["arm"]): row["result"] for row in fill_unrun(roster, runs, digest, cases)}
    counts = dict(adjudicated=0, unknown=0, compared=0, compared_defects=0, compared_controls=0,
                  unreviewed=0, incomplete_checks=0, overlapping_catches=0, shared_misses=0,
                  additional_false_alarms=0)
    unique = {arm: 0 for arm in ARMS}
    catches = {arm: 0 for arm in ARMS}
    verdicts = {result: 0 for result in RESULTS}
    prices, times = [], []
    for item in roster:
        ident = item["id"]
        label = by_label[ident]
        if label["label"] not in ("defect", "clean") or not label["corroborated"]:
            counts["unknown"] += 1
            continue
        counts["adjudicated"] += 1
        arms = {arm: by_run[(ident, arm)] for arm in ARMS}
        verdicts[combined_verdict(arms["ci"], arms["private"], arms["review"])] += 1
        if arms["review"] == "unrun":
            counts["unreviewed"] += 1
            continue
        if "unrun" in arms.values():
            counts["incomplete_checks"] += 1
            continue
        counts["compared"] += 1
        measured = costs.get(ident, {})
        if measured.get("cost_micros") is not None:
            prices.append(measured["cost_micros"])
        if measured.get("seconds") is not None:
            times.append(measured["seconds"])
        flagged = [arm for arm in ARMS if arms[arm] == "flag"]
        if label["label"] == "defect":
            counts["compared_defects"] += 1
            for arm in flagged:
                catches[arm] += 1
            if not flagged:
                counts["shared_misses"] += 1
            elif len(flagged) == 1:
                unique[flagged[0]] += 1
            elif "review" in flagged:
                counts["overlapping_catches"] += 1
        else:
            counts["compared_controls"] += 1
            if flagged == ["review"]:
                counts["additional_false_alarms"] += 1
    compared = counts["compared"]
    missing_cost = compared - len(prices)
    return {
        **counts,
        "selected": len(roster),
        "coverage": compared / counts["adjudicated"] if counts["adjudicated"] else None,
        "catches": catches,
        "unique_catches": unique,
        "combined": verdicts,
        "review_cost_micros": sum(prices) if prices and not missing_cost else None,
        "missing_cost": missing_cost,
        "review_median_seconds": _rank(times, 0.5),
        "review_p90_seconds": _rank(times, 0.9),
        "missing_time": compared - len(times),
        "evidence": evidence,
        "enable_reviewer": False,
        "decision": None,
    }


def read_paired(stream):
    rows = []
    seen = set()
    for index, item in _iter_objects(stream):
        _require_fields(item, PAIRED_FIELDS, index)
        if _has_nul(item):
            raise TrialError("nul", index)
        ident, seed, model, budget, evaluator, arm, result = (item[name] for name in PAIRED_FIELDS)
        if not isinstance(ident, str) or not ID_RE.fullmatch(ident):
            raise TrialError("invalid_id", index)
        if isinstance(seed, bool) or not isinstance(seed, int) or seed < 0:
            raise TrialError("invalid_seed", index)
        if not isinstance(model, str) or not model.strip() or len(model) > 64:
            raise TrialError("invalid_model", index)
        if isinstance(budget, bool) or not isinstance(budget, int) or budget < 1:
            raise TrialError("invalid_budget", index)
        if not isinstance(evaluator, str) or not DIGEST_RE.fullmatch(evaluator):
            raise TrialError("invalid_digest", index)
        if arm not in PAIRED_ARMS:
            raise TrialError("invalid_arm", index)
        if result not in RESULTS:
            raise TrialError("invalid_result", index)
        key = (ident, seed, model, budget, arm)
        if key in seen:
            raise TrialError("duplicate_arm", index)
        seen.add(key)
        rows.append({
            "id": ident, "seed": seed, "model": model, "budget": budget,
            "evaluator": evaluator, "arm": arm, "result": result,
        })
    return rows


def paired(rows):
    groups = {}
    for row in rows:
        key = (row["id"], row["seed"], row["model"])
        groups.setdefault(key, []).append(row)
    counts = {
        "both_pass": 0,
        "both_fail": 0,
        "visible_only": 0,
        "withheld_only": 0,
        "incomplete": 0,
    }
    for group in groups.values():
        by_arm = {}
        budgets = set()
        evaluators = set()
        duplicate = False
        for row in group:
            budgets.add(row["budget"])
            evaluators.add(row["evaluator"])
            if row["arm"] in by_arm:
                duplicate = True
            by_arm[row["arm"]] = row
        if duplicate:
            raise TrialError("duplicate_arm", 0)
        visible = by_arm.get("visible")
        withheld = by_arm.get("withheld")
        if (
            visible is None or withheld is None
            or len(budgets) != 1 or len(evaluators) != 1
            or visible["result"] == "unrun" or withheld["result"] == "unrun"
        ):
            counts["incomplete"] += 1
            continue
        if visible["result"] == "pass" and withheld["result"] == "pass":
            counts["both_pass"] += 1
        elif visible["result"] == "flag" and withheld["result"] == "flag":
            counts["both_fail"] += 1
        elif visible["result"] == "pass" and withheld["result"] == "flag":
            counts["visible_only"] += 1
        elif visible["result"] == "flag" and withheld["result"] == "pass":
            counts["withheld_only"] += 1
        else:
            counts["incomplete"] += 1
    counts["secrecy_effect"] = None
    counts["decision"] = None
    return counts


def freeze(cases):
    ordered = sorted(cases, key=lambda row: row["id"])
    payload = json.dumps(ordered, sort_keys=True, separators=(",", ":"), ensure_ascii=False)
    return hashlib.sha256(payload.encode("utf-8")).hexdigest()


def freeze_report(cases):
    return {
        "digest": freeze(cases),
        "rows": len(cases),
        "ready": sum(1 for row in cases if row["status"] == "ready"),
        "cannot_author": sum(1 for row in cases if row["status"] == "cannot_author"),
        "seconds": sum(row["seconds"] for row in cases),
    }


def blind_rows(rows):
    return [{"id": row["id"], "ticket": row["ticket"]} for row in rows]


def _open_text(path):
    try:
        return open(path, encoding="utf-8")
    except (OSError, UnicodeError):
        raise TrialError("unreadable", 0) from None


def _read_freeze(path):
    try:
        with open(path, encoding="utf-8") as stream:
            text = stream.read()
    except (OSError, UnicodeError):
        raise TrialError("unreadable", 0) from None
    digest = text[:-1] if text.endswith("\n") else text
    if text != digest + "\n" or not DIGEST_RE.fullmatch(digest):
        raise TrialError("invalid_digest", 0)
    return digest


def _write_freeze(path, digest):
    flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL
    try:
        fd = os.open(path, flags, 0o600)
    except OSError:
        raise TrialError("unwritable", 0) from None
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as stream:
            stream.write(digest + "\n")
    except OSError:
        raise TrialError("unwritable", 0) from None


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    blind = sub.add_parser("blind")
    blind.add_argument("roster")
    frozen = sub.add_parser("freeze")
    frozen.add_argument("roster")
    frozen.add_argument("cases")
    frozen.add_argument("--out", required=True)
    scored = sub.add_parser("score")
    scored.add_argument("roster")
    scored.add_argument("cases")
    scored.add_argument("labels")
    scored.add_argument("runs")
    scored.add_argument("--freeze-file", required=True)
    review_cmd = sub.add_parser("reviewer")
    for name in ("roster", "cases", "labels", "runs"):
        review_cmd.add_argument(name)
    review_cmd.add_argument("--freeze-file", required=True)
    review_cmd.add_argument("--costs")
    review_cmd.add_argument("--evidence", choices=EVIDENCE, default="unspecified")
    paired_cmd = sub.add_parser("paired")
    paired_cmd.add_argument("paired")
    args = parser.parse_args(argv)
    try:
        if args.command == "blind":
            with _open_text(args.roster) as stream:
                rows = read_roster(stream)
            for row in blind_rows(rows):
                print(json.dumps(row, separators=(",", ":"), ensure_ascii=False))
            return 0
        if args.command == "freeze":
            with _open_text(args.roster) as stream:
                roster = read_roster(stream)
            with _open_text(args.cases) as stream:
                cases = read_cases(stream, roster)
            report = freeze_report(cases)
            _write_freeze(args.out, report["digest"])
            print(json.dumps(report, separators=(",", ":"), sort_keys=True))
            return 0
        if args.command == "paired":
            with _open_text(args.paired) as stream:
                rows = read_paired(stream)
            print(json.dumps(paired(rows), separators=(",", ":"), sort_keys=True))
            return 0
        digest = _read_freeze(args.freeze_file)
        with _open_text(args.roster) as stream:
            roster = read_roster(stream)
        with _open_text(args.cases) as stream:
            cases = read_cases(stream, roster)
        with _open_text(args.labels) as stream:
            labels = read_labels(stream, roster)
        with _open_text(args.runs) as stream:
            runs = read_runs(stream, roster, digest)
        if args.command == "reviewer":
            costs = {}
            if args.costs is not None:
                with _open_text(args.costs) as stream:
                    costs = read_review_costs(stream, roster)
            report = reviewer(roster, cases, labels, runs, digest, costs, args.evidence)
        else:
            report = score(roster, cases, labels, runs, digest)
        print(json.dumps(report, separators=(",", ":"), sort_keys=True))
        return 0
    except TrialError as exc:
        print(str(exc), file=sys.stderr)
        return 2
    except UnicodeError:
        print("unreadable line 0", file=sys.stderr)
        return 2
    except Exception:
        print("invalid line 0", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
