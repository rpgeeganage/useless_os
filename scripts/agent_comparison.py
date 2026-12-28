#!/usr/bin/env python3
"""Compare two agents from attempts that were already recorded."""
import argparse
from collections import Counter
import json
import math
from pathlib import Path
import re
import sys

ID = re.compile(r"[a-z0-9][a-z0-9._-]{0,63}")
DIGEST = re.compile(r"[0-9a-f]{64}")
REVISION = re.compile(r"[0-9a-f]{40}")
JOIN = ("suite_sha256", "revision", "environment", "time_budget_s", "token_budget")
MEASURES = ("elapsed_s", "intervention_minutes", "cost_micros")
FIELDS = {"agent", "task", "attempt", "verdict", "verified", *JOIN, *MEASURES}
VERDICTS = ("pass", "fail", "inconclusive", "unavailable")
MAX_ATTEMPTS = 10000
MAX_BYTES = 16 * 1024 * 1024


def _name(value, pattern=ID):
    return isinstance(value, str) and pattern.fullmatch(value) is not None


def _count(value, low=0):
    return type(value) is int and low <= value <= 10 ** 15


def _measure(value):
    return value is None or (type(value) in (int, float) and math.isfinite(value) and 0 <= value <= 10 ** 15)


def _valid(row, agents):
    return (isinstance(row, dict) and set(row) == FIELDS and row["agent"] in agents
            and _name(row["task"]) and _count(row["attempt"], 1)
            and _name(row["suite_sha256"], DIGEST) and _name(row["revision"], REVISION)
            and _name(row["environment"]) and _count(row["time_budget_s"], 1) and _count(row["token_budget"], 1)
            and row["verdict"] in VERDICTS and type(row["verified"]) is bool
            and all(_measure(row[m]) for m in MEASURES))


def _total(rows, measure):
    values = [row[measure] for row in rows]
    missing = sum(v is None for v in values)
    return {"total": None if missing or not values else sum(values), "observed": len(values) - missing,
            "missing": missing}


def _success(row):
    return row["verdict"] == "pass" and row["verified"]


def compare(document):
    if not isinstance(document, dict) or set(document) != {"schema", "evidence", "agents", "attempts"}:
        raise ValueError("invalid_comparison")
    agents, attempts = document["agents"], document["attempts"]
    if (document["schema"] != 1 or type(document["schema"]) is not int or document["evidence"] not in ("fixture", "field")
            or not isinstance(agents, list) or len(agents) != 2 or not all(_name(a) for a in agents)
            or agents[0] == agents[1] or not isinstance(attempts, list) or len(attempts) > MAX_ATTEMPTS):
        raise ValueError("invalid_comparison")

    tasks, invalid_attempts, tainted = {}, 0, set()
    for row in attempts:
        if not _valid(row, agents):
            invalid_attempts += 1
            if isinstance(row, dict) and _name(row.get("task")):
                tainted.add(row["task"])
            continue
        tasks.setdefault(row["task"], {a: [] for a in agents})[row["agent"]].append(row)

    excluded = Counter()
    paired = []
    for task in sorted(set(tasks) | tainted):
        sides = tasks.get(task, {a: [] for a in agents})
        rows = [r for a in agents for r in sides[a]]
        if task in tainted or any(len({r["attempt"] for r in sides[a]}) != len(sides[a]) for a in agents):
            excluded["invalid"] += 1
            continue
        mismatch = next((f for f in JOIN if len({r[f] for r in rows}) > 1), None)
        if mismatch:
            excluded["mismatch_" + mismatch] += 1
            continue
        if any(not sides[a] for a in agents):
            excluded["missing"] += 1
            continue
        if any(r["verdict"] == "unavailable" for r in rows):
            excluded["unavailable"] += 1
            continue
        if any(r["verdict"] == "inconclusive" or (r["verdict"] == "pass" and not r["verified"]) for r in rows):
            excluded["unverified"] += 1
            continue
        paired.append(sides)

    outcome = Counter()
    for sides in paired:
        left, right = (any(_success(r) for r in sides[a]) for a in agents)
        outcome["both" if left and right else agents[0] + "_only" if left else agents[1] + "_only" if right else "neither"] += 1

    scores = {}
    for agent in agents:
        rows = [r for sides in paired for r in sides[agent]]
        wins = sum(any(_success(r) for r in sides[agent]) for sides in paired)
        cost = _total(rows, "cost_micros")
        raw = [r for sides in tasks.values() for r in sides[agent]]
        scores[agent] = {
            "verified_successes": wins, "compared_tasks": len(paired), "attempts": len(rows),
            "raw_passes": sum(_success(r) for r in raw), "raw_attempts": len(raw),
            "elapsed_s": _total(rows, "elapsed_s"),
            "intervention_minutes": _total(rows, "intervention_minutes"),
            "cost_micros": cost,
            "cost_micros_per_success": cost["total"] / wins if cost["total"] is not None and wins else None,
        }

    a, b = agents
    leader = None
    if paired and not excluded and not invalid_attempts and outcome[a + "_only"] != outcome[b + "_only"]:
        leader = a if outcome[a + "_only"] > outcome[b + "_only"] else b
    return {
        "evidence": document["evidence"], "field_validated": False,
        "tasks": len(set(tasks) | tainted), "paired_tasks": len(paired),
        "excluded": dict(sorted(excluded.items())), "invalid_attempts": invalid_attempts,
        "pairs": {"both": outcome["both"], "neither": outcome["neither"],
                  "only": {a: outcome[a + "_only"], b: outcome[b + "_only"]}},
        "agents": scores, "leader": leader,
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("records", type=Path)
    args = parser.parse_args(argv)
    try:
        raw = args.records.read_bytes()
        if len(raw) > MAX_BYTES:
            raise ValueError("too_large")
        report = compare(json.loads(raw))
    except (OSError, ValueError, TypeError, OverflowError, RecursionError):
        print(json.dumps({"error": "invalid_comparison"}), file=sys.stderr)
        return 2
    print(json.dumps(report, sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(main())
