#!/usr/bin/env python3
"""Summarize de-identified local pilot records by team and week."""
import argparse
import datetime as dt
import json
import re
import sys

CHECK_FIELDS = {
    "team", "user", "change", "check", "week", "eligible", "attempted", "outcome",
    "adjudication", "adjudicated_at", "override", "accepted", "cost_micros", "evidence",
}
WEEK_FIELDS = {"team", "week", "support_minutes", "setup_to_result_seconds", "evidence"}
MUTABLE = {"adjudication", "adjudicated_at", "override", "accepted"}
OUTCOMES = {"alert", "pass", "failed", "inconclusive", None}
WEEK = re.compile(r"([0-9]{4})-W([0-9]{2})\Z")


class SummaryError(ValueError):
    pass


def _fail(reason):
    raise SummaryError(reason)


def _text(value):
    if not isinstance(value, str) or not value or len(value) > 128:
        _fail("identifier")


def _count(value, nullable=True):
    if value is None and nullable:
        return
    if type(value) is not int or value < 0:
        _fail("count")


def _week(value):
    match = WEEK.match(value) if isinstance(value, str) else None
    if not match:
        _fail("week")
    try:
        return dt.date.fromisocalendar(int(match[1]), int(match[2]), 1)
    except ValueError:
        _fail("week")


def _closed(row, fields):
    if not isinstance(row, dict) or set(row) != fields:
        _fail("fields")
    if row["evidence"] not in ("observed", "simulated"):
        _fail("evidence")
    _text(row["team"])
    _week(row["week"])


def _check(row):
    _closed(row, CHECK_FIELDS)
    for name in ("user", "change", "check"):
        _text(row[name])
    for name in ("eligible", "attempted", "override"):
        if type(row[name]) is not bool:
            _fail("flag")
    if row["accepted"] is not None and type(row["accepted"]) is not bool:
        _fail("accepted")
    if row["outcome"] not in OUTCOMES:
        _fail("outcome")
    if row["adjudication"] not in ("defect", "clean", None):
        _fail("adjudication")
    _count(row["adjudicated_at"])
    _count(row["cost_micros"])
    if row["attempted"] != (row["outcome"] is not None):
        _fail("attempt")
    if row["attempted"] and not row["eligible"]:
        _fail("attempt")
    if (row["adjudication"] is None) != (row["adjudicated_at"] is None):
        _fail("adjudication")
    if row["adjudication"] is not None and row["outcome"] not in ("alert", "pass"):
        _fail("adjudication")


def _merge(old, new):
    """Keep one record per check. A later adjudication replaces an earlier one."""
    if any(old[name] != new[name] for name in CHECK_FIELDS - MUTABLE):
        _fail("conflicting duplicate")
    if old == new:
        return old
    before, after = old["adjudicated_at"], new["adjudicated_at"]
    if after is not None and (before is None or after > before):
        return new
    if before is not None and (after is None or before > after):
        return old
    _fail("conflicting duplicate")


def _ratio(top, bottom):
    return top / bottom if bottom else None


def _measure(rows):
    eligible = [r for r in rows if r["eligible"]]
    tried = [r for r in eligible if r["attempted"]]
    alerts = [r for r in tried if r["outcome"] == "alert"]
    judged_alerts = [r for r in alerts if r["adjudication"] is not None]
    catches = [r for r in alerts if r["adjudication"] == "defect"]
    clean = [r for r in tried if r["adjudication"] == "clean"]
    false_alerts = [r for r in clean if r["outcome"] == "alert"]

    changes = {}
    for r in sorted(tried, key=lambda r: (r["adjudicated_at"] or -1)):
        state = changes.get(r["change"])
        if r["accepted"] is not None:
            state = r["accepted"]
        changes[r["change"]] = state
    accepted = sum(state is True for state in changes.values())
    unknown_acceptance = sum(state is None for state in changes.values())

    missing = sum(r["cost_micros"] is None for r in tried)
    cost = None if missing or not tried else sum(r["cost_micros"] for r in tried)
    per_change = None
    if cost is not None and accepted and not unknown_acceptance:
        per_change = cost / accepted
    return {
        "eligible": len(eligible),
        "excluded": len(rows) - len(eligible),
        "attempted": len(tried),
        "unrun": len(eligible) - len(tried),
        "failed_attempts": sum(r["outcome"] == "failed" for r in tried),
        "inconclusive": sum(r["outcome"] == "inconclusive" for r in tried),
        "alerts": len(alerts),
        "confirmed_catches": len(catches),
        "unadjudicated_alerts": len(alerts) - len(judged_alerts),
        "false_alerts": len(false_alerts),
        "overrides": sum(r["override"] for r in tried),
        "precision": _ratio(len(catches), len(judged_alerts)),
        "false_alerts_per_clean_check": _ratio(len(false_alerts), len(clean)),
        "accepted_changes": accepted,
        "unknown_acceptance": unknown_acceptance,
        "cost_micros": cost,
        "attempts_without_cost": missing,
        "cost_per_accepted_change_micros": per_change,
    }


def summarize(data):
    if not isinstance(data, dict) or set(data) != {"schema", "checks", "weeks"} or data["schema"] != 1:
        _fail("schema")
    if not isinstance(data["checks"], list) or not isinstance(data["weeks"], list):
        _fail("schema")
    checks, duplicates, simulated = {}, 0, 0
    for row in data["checks"]:
        _check(row)
        key = (row["evidence"], row["team"], row["check"])
        if key in checks:
            duplicates += 1
            checks[key] = _merge(checks[key], row)
        else:
            checks[key] = row
    effort = {}
    for row in data["weeks"]:
        _closed(row, WEEK_FIELDS)
        _count(row["support_minutes"])
        _count(row["setup_to_result_seconds"])
        key = (row["evidence"], row["team"], row["week"])
        if key in effort:
            if effort[key] != row:
                _fail("conflicting duplicate")
            duplicates += 1
        effort[key] = row
    simulated = sum(k[0] == "simulated" for k in checks) + sum(k[0] == "simulated" for k in effort)

    teams = {}
    for row in checks.values():
        if row["evidence"] == "observed":
            teams.setdefault(row["team"], {}).setdefault(row["week"], []).append(row)
    for (evidence, team, week) in effort:
        if evidence == "observed":
            teams.setdefault(team, {}).setdefault(week, [])

    report = []
    for index, team in enumerate(sorted(teams), 1):
        weeks, previous, seen_before = [], None, set()
        for number, week in enumerate(sorted(teams[team]), 1):
            rows = teams[team][week]
            start = _week(week)
            users = {r["user"] for r in rows if r["attempted"]}
            if previous is None:
                retained = None
            elif start - previous == dt.timedelta(weeks=1):
                retained = len(users & seen_before)
            else:
                retained = 0
            extra = effort.get(("observed", team, week), {})
            weeks.append({
                "week": number,
                "weeks_since_first": (start - _week(min(teams[team]))).days // 7,
                "active_users": len(users),
                "retained_users": retained,
                "support_minutes": extra.get("support_minutes"),
                "setup_to_result_seconds": extra.get("setup_to_result_seconds"),
                **_measure(rows),
            })
            previous, seen_before = start, users
        total = [r for rows in teams[team].values() for r in rows]
        support = [w["support_minutes"] for w in weeks]
        report.append({
            "team": index,
            "weeks": weeks,
            "total": {
                **_measure(total),
                "support_minutes": None if None in support else sum(support),
            },
        })
    return {
        "teams": report,
        "duplicates_removed": duplicates,
        "simulated_records_excluded": simulated,
        "validated": False,
        "requires": "pilot and recovery field decision criteria",
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("records")
    args = parser.parse_args(argv)
    try:
        with open(args.records, encoding="utf-8") as stream:
            result = summarize(json.load(stream))
    except (OSError, ValueError, TypeError) as error:
        reason = str(error) if isinstance(error, SummaryError) else "unreadable records"
        print(json.dumps({"error": reason}), file=sys.stderr)
        return 2
    print(json.dumps(result, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
