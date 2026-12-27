"""Keep one day of paired numeric samples and assess rolling service targets."""
import argparse
import contextlib
import hashlib
import json
import os
from pathlib import Path
import sqlite3
import sys
import time

from . import metrics, pool

MINUTE = 60000
DAY = 1440


def record(db, observation, now):
    """One reading per UTC minute. Repeated scrapes cannot fill a window."""
    stamp = observation["observed_ms"]
    if not now - 2 * MINUTE <= stamp <= now + 5000:
        raise ValueError("stale device clock")
    db.execute("CREATE TABLE IF NOT EXISTS history(minute INTEGER PRIMARY KEY, at INTEGER, gauges TEXT)")
    db.execute("BEGIN IMMEDIATE")
    try:
        last = db.execute("SELECT max(at) FROM history").fetchone()[0]
        if last and stamp < last:
            raise ValueError("device clock moved backwards")
        minute = stamp // MINUTE
        db.execute("DELETE FROM history WHERE minute<=?", (minute - DAY,))
        db.execute("INSERT OR REPLACE INTO history VALUES(?,?,?)",
                   (minute, stamp, json.dumps(observation["gauges"])))
        db.commit()
    except (sqlite3.Error, ValueError):
        db.rollback()
        raise


def rules(config):
    if not isinstance(config, dict) or not config or not set(config) <= metrics.GAUGES:
        raise ValueError("use known factory gauges")
    for key, item in config.items():
        if (not isinstance(item, dict) or set(item) not in
                ({"max", "minutes", "passPercent"}, {"min", "minutes", "passPercent"})
                or any(type(n) is not int or not 0 <= n < 2**64 for n in item.values())
                or not 1 <= item["minutes"] <= DAY or not 1 <= item["passPercent"] <= 100):
            raise ValueError("invalid service target for " + key)
    return config


def evaluate(db, config, now):
    rules(config)
    db.execute("CREATE TABLE IF NOT EXISTS history(minute INTEGER PRIMARY KEY, at INTEGER, gauges TEXT)")
    entries = db.execute("SELECT minute, at, gauges FROM history ORDER BY minute DESC LIMIT 1440").fetchall()
    stamp = entries[0][1] if entries else None
    samples = {m: json.loads(data) for m, _, data in entries}
    targets = {}
    for key, rule in sorted(config.items()):
        span, required = rule["minutes"], rule["passPercent"]
        values = [samples.get(m, {}).get(key) for m in range(stamp // MINUTE - span + 1, stamp // MINUTE + 1)] if stamp else []
        readings = [n for n in values if n is not None]
        trend = {"samples": len(readings), "missing": span - len(readings)}
        if readings:
            trend.update(first=readings[0], last=readings[-1], change=readings[-1]-readings[0],
                         mean=sum(readings)//len(readings), peak=max(readings))
        if stamp and not -5000 <= now-stamp <= 2*MINUTE:
            status = "stale"
        elif len(readings) < span:
            status = "insufficient"
        else:
            passed = sum(n <= rule["max"] if "max" in rule else n >= rule["min"] for n in readings)
            trend.update(passing=passed, pass_percent=100*passed//span)
            status = "met" if passed*100 >= required*span else "breached"
        targets[key] = {**trend, "status": status, "target": rule}
    alerts = [key for key, item in targets.items() if item["status"] == "breached"]
    unknown = [key for key, item in targets.items() if item["status"] in ("insufficient", "stale")]
    return {"observed_ms": stamp, "targets": targets, "alerts": alerts, "unknown": unknown,
            "ready": not alerts and not unknown}


def prometheus(report):
    lines = [f'useless_factory_targets_observed_ms {report["observed_ms"] or 0}']
    for key, item in report["targets"].items():
        numbers = {"alert": int(key in report["alerts"]), "unknown": int(key in report["unknown"]),
                   "missing": item["missing"], "samples": item["samples"]}
        for stat in ("change", "mean", "peak", "pass_percent"):
            if stat in item:
                numbers[stat] = item[stat]
        lines.extend(f"useless_factory_target_{key}_{stat} {n}" for stat, n in numbers.items())
    return "\n".join(lines)+"\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("sample", "show"))
    parser.add_argument("--profile", default=os.getenv("USELESS_OS_PROFILE"))
    parser.add_argument("--targets", type=Path, required=True)
    parser.add_argument("--format", choices=("json", "prometheus"), default="json")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    try:
        config = rules(json.loads(args.targets.read_text()))
        pin = pool.pairing(args.profile)
        scope = hashlib.sha256(json.dumps(pin).encode()).hexdigest()
        path = pool.private_root() / ("health-" + scope + ".sqlite3")
        with contextlib.suppress(FileExistsError):
            path.touch(mode=0o600, exist_ok=False)
        pool.agent_setup.private(path)
        with contextlib.closing(sqlite3.connect(path, isolation_level=None)) as db:
            if args.command == "sample":
                reading = json.loads(metrics.extract(pool.connect(args.profile, pin), "json"))
                record(db, reading, time.time_ns()//1000000)
            result = evaluate(db, config, time.time_ns()//1000000)
        body = prometheus(result) if args.format == "prometheus" else json.dumps(result, sort_keys=True)+"\n"
        if args.output:
            metrics.write(args.output, body)
        else:
            sys.stdout.write(body)
        return 1 if result["alerts"] else 2 if result["unknown"] else 0
    except (*pool.ERRORS, sqlite3.Error, AttributeError) as exc:
        print(f"{type(exc).__name__}. Check the profile, targets, measurement time and destination.", file=sys.stderr)
        return 3


if __name__ == "__main__":
    sys.exit(main())
