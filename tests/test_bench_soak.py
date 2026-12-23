#!/usr/bin/env python3
import json
import os
import sys
import tempfile
import unittest
from datetime import datetime, timezone

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
sys.path.insert(0, os.path.join(ROOT, "scripts"))

import bench_soak


START = datetime(2026, 12, 23, 0, 0, tzinfo=timezone.utc)


def healthy(slot, **overrides):
    values = dict(
        slot=slot,
        ready=True,
        model_ok=True,
        uptime_s=60,
        rss_bytes=1024,
        free_bytes=bench_soak.LOW_DISK_BYTES + 1,
        restart_count=0,
        a2c_ok=True,
        network_ok=True,
    )
    values.update(overrides)
    return bench_soak.Sample(**values)


class BenchSoakTests(unittest.TestCase):
    def test_week_has_10080_slots(self):
        slots = bench_soak.week_slots(START)
        self.assertEqual(len(slots), 10080)
        self.assertEqual(slots[0], "2026-12-23T00:00Z")
        self.assertEqual(slots[-1], "2026-12-29T23:59Z")

    def test_lost_minutes_count_as_unavailable(self):
        state = bench_soak.SoakState(device_id="bench-fixture", start=bench_soak.minute_key(START))
        slots = bench_soak.week_slots(START)
        bench_soak.record_sample(state, healthy(slots[0]))
        bench_soak.record_sample(state, healthy(slots[2]))
        summary = bench_soak.summarize(state, START)
        self.assertEqual(summary["denominator"], 10080)
        self.assertEqual(summary["missing_unplanned"], 10078)
        self.assertEqual(summary["unavailable"], 10078)
        self.assertEqual(summary["available"], 2)
        self.assertFalse(summary["device_run"])

    def test_planned_downtime_is_outside_the_denominator(self):
        state = bench_soak.SoakState(device_id="bench-fixture", start=bench_soak.minute_key(START))
        state.maintenance.append(("2026-12-23T00:00:00Z", "2026-12-23T00:10:00Z"))
        slots = bench_soak.week_slots(START)
        for slot in slots[10:]:
            bench_soak.record_sample(state, healthy(slot))
        summary = bench_soak.summarize(state, START)
        self.assertEqual(summary["planned_downtime"], 10)
        self.assertEqual(summary["denominator"], 10070)
        self.assertEqual(summary["missing_unplanned"], 0)
        self.assertEqual(summary["available"], 10070)
        self.assertEqual(summary["unavailable"], 0)

    def test_monitor_restart_resumes_from_local_state(self):
        state = bench_soak.SoakState(device_id="bench-fixture", start=bench_soak.minute_key(START))
        slots = bench_soak.week_slots(START)
        bench_soak.record_sample(state, healthy(slots[0]))
        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, "soak.json")
            bench_soak.save_state(path, state)
            resumed = bench_soak.load_state(path)
            self.assertIsNotNone(resumed)
            bench_soak.record_sample(resumed, healthy(slots[1]))
            summary = bench_soak.summarize(resumed, START)
            self.assertEqual(summary["observed"], 2)
            self.assertEqual(summary["available"], 2)

    def test_low_disk_is_unavailable_and_does_not_delete(self):
        state = bench_soak.SoakState(device_id="bench-fixture", start=bench_soak.minute_key(START))
        slot = bench_soak.week_slots(START)[0]
        bench_soak.record_sample(state, healthy(slot, free_bytes=1024))
        summary = bench_soak.summarize(state, START)
        self.assertEqual(summary["low_disk"], 1)
        self.assertEqual(summary["unavailable"], 10080)
        self.assertEqual(summary["available"], 0)
        self.assertIn("delete", bench_soak.FORBIDDEN_ACTIONS)

    def test_network_loss_is_unavailable_and_does_not_change_network(self):
        state = bench_soak.SoakState(device_id="bench-fixture", start=bench_soak.minute_key(START))
        slot = bench_soak.week_slots(START)[0]
        bench_soak.record_sample(state, healthy(slot, network_ok=False))
        summary = bench_soak.summarize(state, START)
        self.assertEqual(summary["network_loss"], 1)
        self.assertEqual(summary["available"], 0)
        self.assertIn("network-change", bench_soak.FORBIDDEN_ACTIONS)

    def test_duplicate_observations_are_ignored(self):
        state = bench_soak.SoakState(device_id="bench-fixture", start=bench_soak.minute_key(START))
        slot = bench_soak.week_slots(START)[0]
        bench_soak.record_sample(state, healthy(slot, uptime_s=10))
        bench_soak.record_sample(state, healthy(slot, uptime_s=99))
        self.assertEqual(state.samples[slot]["uptime_s"], 10)
        self.assertEqual(state.duplicates, [slot])
        summary = bench_soak.summarize(state, START)
        self.assertEqual(summary["duplicates"], 1)
        self.assertEqual(summary["observed"], 1)
        self.assertEqual(summary["available"], 1)

    def test_dry_run_default_uses_utc_and_fixture_clock(self):
        code = bench_soak.main(
            ["--dry-run", "--clock", "2026-12-23T00:00:00Z", "--device-id", "bench-fixture"]
        )
        self.assertEqual(code, 0)

    def test_live_flag_refuses_to_claim_a_device_run(self):
        code = bench_soak.main(["--live", "--clock", "2026-12-23T00:00:00Z"])
        self.assertEqual(code, 2)


if __name__ == "__main__":
    unittest.main()
