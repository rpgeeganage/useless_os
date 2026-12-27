"""Read caller gauges. Write to stdout or atomically replace a local snapshot."""
import argparse
import json
import os
from pathlib import Path
import sys
import tempfile

from .submit import Device


GAUGES = {
    "objectives_finished", "objectives_accepted", "objectives_accepted_percent", "cost_per_accepted_change_micros",
    "jobs_terminal", "jobs_verified_clear", "jobs_verified_percent", "jobs_retried", "jobs_recovered",
    "jobs_cleanup_pending", "jobs_export_attention", "jobs_estimated_cost_micros", "jobs_priced_jobs",
    "jobs_unpriced_agent_jobs", "cache_hit", "cache_stored", "cache_bypassed",
    "integration_passed", "mutations_killed",
    "schedules_blocked", "probes_blocked", "canary_samples", "canary_failures", "canary_slow",
    "daily_reserved_calls", "daily_reserved_unpriced_calls", "daily_reserved_cost_micros", "daily_reserved_objectives",
    *(f"services_last_{s}" for s in ("active", "blocked", "stopped")),
    *(f"incidents_{s}" for s in ("pending", "blocked", "repaired", "repair_failed", "restored", "validating", "superseded")),
    *(f"releases_{state}" for state in ("configured","canary","failed","rolled_back","probe_overdue","paused")),
    *(f"{kind}_{stat}" for kind in ("execution", "queue") for stat in ("mean_ms", "p95_ms", "samples")),
    *(f"stage_{stage}_ms" for stage in ("prepare", "verify", "accept", "probe", "recovery", "rollback", "invoke")),
    *(f"{kind}_{state}" for kind in ("jobs", "operations") for state in
      ("window", "failed", "interrupted", "completed", "running", "waiting", "queued", "cancelled")),
}


def extract(device, fmt):
    data = device.call("factory.metrics")
    gauges = data.get("gauges")
    stamp = data.get("observed_ms")
    if (type(stamp) is not int or stamp <= 0 or not isinstance(gauges, dict)
            or not {"jobs_window", "operations_window"} <= gauges.keys() <= GAUGES
            or any(type(n) is not int or not 0 <= n < 2**64 for n in gauges.values())):
        raise ValueError("unexpected metrics")
    if fmt == "prometheus":
        return f"# TYPE useless_factory_observed_ms gauge\nuseless_factory_observed_ms {stamp}\n" + "".join(f"# TYPE useless_factory_{key} gauge\nuseless_factory_{key} {value}\n"
                       for key, value in sorted(gauges.items()))
    return json.dumps({"observed_ms": stamp, "gauges": gauges}, sort_keys=True) + "\n"


def write(path, body):
    with tempfile.NamedTemporaryFile(dir=path.parent, mode="w", encoding="utf-8", delete=False) as tmp:
        try:
            tmp.write(body)
            tmp.flush()
            os.fsync(tmp.fileno())
            os.replace(tmp.name, path)
        finally:
            Path(tmp.name).unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--format", choices=("json", "prometheus"), default="json")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    try:
        body = extract(Device.from_env(), args.format)
        if args.output:
            write(args.output, body)
        else:
            sys.stdout.write(body)
    except (ValueError, TypeError, AttributeError, RuntimeError, OSError, KeyError) as exc:
        sys.exit(f"{type(exc).__name__}. Metrics unavailable. Check identity, permissions and destination.")


if __name__ == "__main__":
    main()
