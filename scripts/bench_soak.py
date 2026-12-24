#!/usr/bin/env python3
"""Read-only seven-day bench monitor.

Default is a local dry run. The monitor never reboots, unplugs, changes
networking, or deletes data. A simulation never qualifies as a device run.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
from dataclasses import dataclass, field
from datetime import datetime, timedelta, timezone
from typing import Iterable

SLOTS_PER_WEEK = 10080
LOW_DISK_BYTES = 256 * 1024 * 1024
FORBIDDEN_ACTIONS = ("reboot", "unplug", "network-change", "delete")


def utc_now() -> datetime:
    return datetime.now(timezone.utc)


def parse_utc(value: str) -> datetime:
    text = value.strip()
    if text.endswith("Z"):
        text = text[:-1] + "+00:00"
    stamp = datetime.fromisoformat(text)
    if stamp.tzinfo is None:
        stamp = stamp.replace(tzinfo=timezone.utc)
    return stamp.astimezone(timezone.utc)


def minute_key(stamp: datetime) -> str:
    return stamp.astimezone(timezone.utc).replace(second=0, microsecond=0).strftime(
        "%Y-%m-%dT%H:%MZ"
    )


def week_slots(start: datetime) -> list[str]:
    origin = start.astimezone(timezone.utc).replace(second=0, microsecond=0)
    return [minute_key(origin + timedelta(minutes=offset)) for offset in range(SLOTS_PER_WEEK)]


@dataclass
class FixtureClock:
    current: datetime

    def now(self) -> datetime:
        return self.current.astimezone(timezone.utc)

    def advance(self, minutes: int = 1) -> None:
        self.current = self.now() + timedelta(minutes=minutes)


@dataclass
class Sample:
    slot: str
    ready: bool
    model_ok: bool
    uptime_s: int
    rss_bytes: int
    free_bytes: int
    restart_count: int
    a2c_ok: bool
    network_ok: bool = True
    device_id: str = "bench-fixture"

    def available(self) -> bool:
        return (
            self.ready
            and self.model_ok
            and self.a2c_ok
            and self.network_ok
            and self.free_bytes >= LOW_DISK_BYTES
        )


@dataclass
class SoakState:
    device_id: str
    start: str
    samples: dict[str, dict] = field(default_factory=dict)
    duplicates: list[str] = field(default_factory=list)
    maintenance: list[tuple[str, str]] = field(default_factory=list)

    def to_json(self) -> dict:
        return {
            "device_id": self.device_id,
            "start": self.start,
            "samples": self.samples,
            "duplicates": self.duplicates,
            "maintenance": self.maintenance,
            "simulation": True,
        }

    @classmethod
    def from_json(cls, payload: dict) -> "SoakState":
        return cls(
            device_id=payload["device_id"],
            start=payload["start"],
            samples=dict(payload.get("samples") or {}),
            duplicates=list(payload.get("duplicates") or []),
            maintenance=[tuple(item) for item in payload.get("maintenance") or []],
        )


def in_maintenance(slot: str, windows: Iterable[tuple[str, str]]) -> bool:
    stamp = parse_utc(slot)
    for start, end in windows:
        if parse_utc(start) <= stamp < parse_utc(end):
            return True
    return False


def record_sample(state: SoakState, sample: Sample) -> None:
    if sample.slot in state.samples:
        state.duplicates.append(sample.slot)
        return
    state.samples[sample.slot] = {
        "ready": sample.ready,
        "model_ok": sample.model_ok,
        "uptime_s": sample.uptime_s,
        "rss_bytes": sample.rss_bytes,
        "free_bytes": sample.free_bytes,
        "restart_count": sample.restart_count,
        "a2c_ok": sample.a2c_ok,
        "network_ok": sample.network_ok,
        "low_disk": sample.free_bytes < LOW_DISK_BYTES,
        "device_id": sample.device_id,
    }


def summarize(state: SoakState, start: datetime | None = None) -> dict:
    origin = parse_utc(state.start) if start is None else start
    slots = week_slots(origin)
    planned = 0
    observed = 0
    unavailable = 0
    missing = 0
    low_disk = 0
    network_loss = 0
    for slot in slots:
        if in_maintenance(slot, state.maintenance):
            planned += 1
            continue
        sample = state.samples.get(slot)
        if sample is None:
            missing += 1
            unavailable += 1
            continue
        observed += 1
        if sample.get("low_disk"):
            low_disk += 1
        if not sample.get("network_ok", True):
            network_loss += 1
        healthy = (
            sample.get("ready")
            and sample.get("model_ok")
            and sample.get("a2c_ok")
            and sample.get("network_ok", True)
            and not sample.get("low_disk")
        )
        if not healthy:
            unavailable += 1
    denominator = SLOTS_PER_WEEK - planned
    available = denominator - unavailable
    return {
        "slots": SLOTS_PER_WEEK,
        "planned_downtime": planned,
        "denominator": denominator,
        "observed": observed,
        "missing_unplanned": missing,
        "unavailable": unavailable,
        "available": available,
        "low_disk": low_disk,
        "network_loss": network_loss,
        "duplicates": len(state.duplicates),
        "simulation": True,
        "device_run": False,
    }


def load_state(path: str) -> SoakState | None:
    if not path or not os.path.exists(path):
        return None
    with open(path, encoding="utf-8") as handle:
        return SoakState.from_json(json.load(handle))


def save_state(path: str, state: SoakState) -> None:
    directory = os.path.dirname(path)
    if directory:
        os.makedirs(directory, exist_ok=True)
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as handle:
        json.dump(state.to_json(), handle, indent=2, sort_keys=True)
        handle.write("\n")
    os.replace(tmp, path)


def dry_run_report(device_id: str, start: datetime) -> dict:
    return {
        "mode": "dry-run",
        "device_id": device_id,
        "start": minute_key(start),
        "slots": SLOTS_PER_WEEK,
        "interval": "1 minute",
        "timezone": "UTC",
        "samples": [
            "readiness",
            "model health",
            "uptime",
            "resident memory",
            "free space",
            "restart count",
            "A2C success",
        ],
        "forbidden": list(FORBIDDEN_ACTIONS),
        "simulation": True,
        "device_run": False,
        "note": "A dry run never qualifies as a device soak.",
    }


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dry-run", action="store_true", default=True)
    parser.add_argument("--live", action="store_true", help="sample a local device; still read-only")
    parser.add_argument("--device-id", default="bench-local")
    parser.add_argument("--clock", help="fixture UTC timestamp, for example 2026-12-23T00:00:00Z")
    parser.add_argument("--state", help="local JSON state path used to resume after a monitor restart")
    parser.add_argument(
        "--maintenance",
        action="append",
        default=[],
        help="planned window START/END in UTC, repeatable",
    )
    return parser


def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    clock = FixtureClock(parse_utc(args.clock)) if args.clock else None
    start = clock.now() if clock else utc_now()
    if args.live:
        print(
            "live soak sampling is a separate field check and is UNRUN here",
            file=sys.stderr,
        )
        print(json.dumps(dry_run_report(args.device_id, start), indent=2))
        return 2
    report = dry_run_report(args.device_id, start)
    if args.state:
        existing = load_state(args.state)
        if existing is not None:
            report["resumed"] = True
            report["recorded_samples"] = len(existing.samples)
    print(json.dumps(report, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(main())
