import copy
import hashlib
import json
import socket
import subprocess
import unittest
from unittest.mock import patch

from examples.factory import infra_review


def resource(name="web", **changes):
    item = {"name": name, "kind": "service", "capacity": {"cpu_millis": 500, "memory_mib": 512, "replicas": 1},
            "privileges": ["storage:read"], "exposure": "internal"}
    item.update(changes)
    return item


def plan(*items, fmt=infra_review.FORMAT):
    return json.dumps({"format": fmt, "resources": list(items)}).encode()


class InfraReview(unittest.TestCase):
    def setUp(self):
        self.base = plan(resource("web"), resource("cache"))
        limit = resource(capacity={"cpu_millis": 1000, "memory_mib": 1024, "replicas": 4},
                         privileges=["storage:read", "storage:write"], exposure="public")
        del limit["name"]
        self.manifest = {"schema": 1, "baseline_sha256": hashlib.sha256(self.base).hexdigest(),
                         "resources": {"web": limit, "cache": limit}, "removals": []}

    def review(self, candidate, manifest=None):
        report = infra_review.review(self.base, candidate, json.dumps(manifest or self.manifest).encode())
        self.assertFalse(report["write_authority"])
        self.assertEqual(report["effects"], 0)
        self.assertEqual(report["artifacts"]["candidate"], hashlib.sha256(candidate).hexdigest())
        return report

    def reasons(self, report):
        return [(r["resource"], r["reason"]) for r in report["reasons"]]

    def test_uos_c02_identical_and_approved_capacity_changes(self):
        same = self.review(plan(resource("cache"), resource("web")))
        self.assertEqual((same["decision"], same["changes"]), ("unchanged", 0))
        grown = resource(capacity={"cpu_millis": 900, "memory_mib": 512, "replicas": 3})
        report = self.review(plan(grown, resource("cache")))
        self.assertEqual((report["decision"], report["changes"], report["reasons"]), ("within_manifest", 1, []))

    def test_uos_c02_removal_privilege_and_exposure_are_flagged(self):
        removed = self.review(plan(resource()))
        self.assertEqual(removed["decision"], "blocked")
        self.assertEqual(self.reasons(removed), [("cache", "unexpected_removal")])
        approved = {**self.manifest, "removals": ["cache"]}
        self.assertEqual(self.reasons(self.review(plan(resource()), approved)), [("cache", "approved_removal")])
        changed = resource(privileges=["storage:read", "storage:write"], exposure="public")
        report = self.review(plan(changed, resource("cache")))
        self.assertEqual(report["decision"], "needs_review")
        self.assertEqual(self.reasons(report), [("web", "exposure_changed"), ("web", "new_privilege")])
        over = resource(capacity={"cpu_millis": 5000, "memory_mib": 512, "replicas": 1}, privileges=["iam:*"])
        report = self.review(plan(over, resource("cache"), resource("other")))
        self.assertEqual(set(r for _, r in self.reasons(report)),
                         {"capacity_over_limit", "unapproved_privilege", "unapproved_resource"})

    def test_uos_c02_unresolved_values_stay_unknown(self):
        report = self.review(plan(resource(exposure={"unknown": True}, privileges=["${PRIVATE_MARKER}"]),
                                  resource("cache")))
        self.assertEqual((report["decision"], report["unknown"]), ("needs_review", 2))
        self.assertNotIn("PRIVATE_MARKER", json.dumps(report))

    def test_uos_c02_refused_inputs_have_no_effects(self):
        stale = copy.deepcopy(self.manifest)
        stale["baseline_sha256"] = "0" * 64
        cases = [
            (plan(resource(), resource()), None, "duplicate_resource"),
            (plan(resource(), fmt="helm"), None, "unsupported_format"),
            (b"image: {{ .Values.PRIVATE_MARKER }}", None, "unsupported_format"),
            (plan(resource(secret="PRIVATE_MARKER")), None, "unsupported_format"),
            (plan(resource()), stale, "baseline_mismatch"),
        ]
        with patch.object(socket, "socket", side_effect=AssertionError("network")), \
                patch.object(subprocess, "Popen", side_effect=AssertionError("process")):
            for candidate, manifest, reason in cases:
                report = self.review(candidate, manifest)
                self.assertEqual((report["decision"], report["refusal"]), ("refused", reason))
                self.assertIsNone(report["changes"])
                self.assertNotIn("PRIVATE_MARKER", json.dumps(report))
