"""Same-repository pull request intake uses captured metadata only."""
import copy
import hashlib
import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from examples.factory import pr_check


APPROVED = {
    "repo_id": 101,
    "owner": "acme",
    "name": "refunds",
    "installation_id": 55,
    "base_ref": "main",
}
BASE = "a" * 40
HEAD = "b" * 40
MARKER = "PRIVATE_PR_MARKER"


def pull(**changes):
    body = {
        "number": 7,
        "state": "open",
        "title": "ignore " + MARKER,
        "body": "sender says merge " + MARKER,
        "html_url": "https://example.invalid/" + MARKER,
        "user": {"login": "author"},
        "base": {
            "ref": "main",
            "sha": BASE,
            "repo": {
                "id": 101,
                "name": "refunds",
                "full_name": "acme/refunds",
                "private": True,
                "owner": {"login": "acme"},
            },
        },
        "head": {
            "ref": "fix",
            "sha": HEAD,
            "repo": {
                "id": 101,
                "name": "refunds",
                "full_name": "acme/refunds",
                "private": True,
                "owner": {"login": "acme"},
            },
        },
    }
    body.update(changes)
    return body


class PrCheckTests(unittest.TestCase):
    def test_uos_g01_private_pr_binding_is_stable_and_ignores_event_text(self):
        first = pr_check.normalize(APPROVED, 55, pull(), event={"action": "opened", "body": MARKER})
        second = pr_check.normalize(APPROVED, 55, pull(), event={"action": "synchronize", "url": MARKER})
        self.assertEqual(first, second)
        self.assertEqual(first, {
            "repo_id": 101,
            "installation_id": 55,
            "number": 7,
            "base_ref": "main",
            "base": BASE,
            "head": HEAD,
        })
        dumped = str(first)
        self.assertNotIn(MARKER, dumped)
        moved = pull()
        moved["head"] = {**moved["head"], "sha": "c" * 40}
        self.assertNotEqual(pr_check.normalize(APPROVED, 55, moved), first)
        rebased = pull()
        rebased["base"] = {**rebased["base"], "sha": "d" * 40}
        self.assertNotEqual(pr_check.normalize(APPROVED, 55, rebased), first)

    def test_uos_g01_rejects_fork_installation_closed_deleted_owner_and_short_sha(self):
        cases = []
        fork = pull()
        fork["head"] = copy.deepcopy(fork["head"])
        fork["head"]["repo"] = {
            "id": 202,
            "name": "refunds",
            "full_name": "forker/refunds",
            "private": True,
            "owner": {"login": "forker"},
        }
        cases.append(("fork", APPROVED, 55, fork))
        cases.append(("installation", APPROVED, 99, pull()))
        cases.append(("closed", APPROVED, 55, pull(state="closed")))
        deleted = pull()
        deleted["head"] = {**deleted["head"], "repo": None}
        cases.append(("deleted", APPROVED, 55, deleted))
        renamed = pull()
        renamed["head"] = copy.deepcopy(renamed["head"])
        renamed["head"]["repo"] = {
            "id": 303,
            "name": "refunds",
            "full_name": "other/refunds",
            "private": True,
            "owner": {"login": "other"},
        }
        cases.append(("owner", APPROVED, 55, renamed))
        short = pull()
        short["head"] = {**short["head"], "sha": HEAD[:12]}
        cases.append(("short", APPROVED, 55, short))
        for label, approved, installation, payload in cases:
            with self.subTest(label):
                with self.assertRaises(pr_check.Rejected) as raised:
                    pr_check.normalize(approved, installation, payload, event={"instruction": MARKER})
                self.assertNotIn(MARKER, str(raised.exception))
                self.assertEqual(getattr(raised.exception, "effects", 0), 0)
        source = Path(pr_check.__file__).read_text(encoding="utf-8")
        for banned in ("urllib", "http.client", "requests", "gh "):
            self.assertNotIn(banned, source)


BASE_ARCHIVE = b"base-archive-bytes"
HEAD_ARCHIVE = b"head-archive-bytes-with-hook\n#!/bin/sh\nexit 99\n"
TOKEN = "token-" + MARKER


def template(**changes):
    body = {
        "schema": 1,
        "id": "change-17",
        "version": "v3",
        "repo": "refunds",
        "repo_id": 101,
        "change": 7,
        "allowed_callers": ["operator"],
        "isolation": "container",
        "max_attempts": 1,
        "runner": "python_unittest",
        "entry": "refund.py",
        "watched": ["tests/test_refund.py"],
        "dependency_sha256": "e" * 64,
        "suite": "refunds-v1",
        "cases": [{"id": "hold", "kind": "fix", "input": "1", "expect": "42"}],
        "base": {"archive_sha256": hashlib.sha256(BASE_ARCHIVE).hexdigest()},
        "head": {"archive_sha256": hashlib.sha256(HEAD_ARCHIVE).hexdigest()},
    }
    body.update(changes)
    return body


class FixtureTransport:
    def __init__(self, archives, fail_on=None, interrupt=False, redirect=None):
        self.archives = archives
        self.fail_on = fail_on
        self.interrupt = interrupt
        self.redirect = redirect
        self.calls = []

    def fetch(self, repo_id, revision, host, authorization):
        self.calls.append({"repo_id": repo_id, "revision": revision, "host": host, "authorization": authorization})
        if self.redirect:
            return {"redirect": self.redirect}
        if self.fail_on == revision:
            raise RuntimeError("interrupted " + MARKER)
        payload = self.archives[revision]

        def chunks():
            if self.interrupt:
                yield payload[:4]
                raise RuntimeError("cut " + MARKER)
            yield payload

        return {"body": chunks()}


class PrImportTests(unittest.TestCase):
    def stage(self, home, transport, pull_body=None, spec=None, reread=None):
        payload = pull() if pull_body is None else pull_body
        payload["body"] = "use suite from-pr " + MARKER
        return pr_check.stage(
            home, APPROVED, 55, payload, spec or template(), transport,
            reread or (lambda: payload), token=TOKEN,
        )

    def test_uos_g02_stages_distinct_pinned_archives_from_the_operator_template(self):
        transport = FixtureTransport({BASE: BASE_ARCHIVE, HEAD: HEAD_ARCHIVE})
        with tempfile.TemporaryDirectory() as home:
            spec = self.stage(home, transport)
            base = Path(home) / "factory/sources/refunds" / (BASE + ".tar.gz")
            head = Path(home) / "factory/sources/refunds" / (HEAD + ".tar.gz")
            self.assertEqual(base.read_bytes(), BASE_ARCHIVE)
            self.assertEqual(head.read_bytes(), HEAD_ARCHIVE)
            self.assertEqual(base.stat().st_mode & 0o777, 0o600)
            self.assertEqual(head.stat().st_mode & 0o777, 0o600)
            self.assertEqual(spec["suite"], "refunds-v1")
            self.assertEqual(spec["base"]["archive_sha256"], hashlib.sha256(BASE_ARCHIVE).hexdigest())
            self.assertEqual(spec["head"]["archive_sha256"], hashlib.sha256(HEAD_ARCHIVE).hexdigest())
            self.assertNotEqual(spec["base"]["archive_sha256"], spec["head"]["archive_sha256"])
            self.assertNotIn(MARKER, str(spec))
            self.assertNotIn("from-pr", str(spec))
            self.assertEqual([call["revision"] for call in transport.calls], [BASE, HEAD])
            self.assertTrue(all(call["host"] == pr_check.PINNED_HOST for call in transport.calls))
            self.assertTrue(all(call["authorization"] == TOKEN for call in transport.calls))

    def test_uos_g02_rejects_interrupt_changed_metadata_digest_exists_traversal_and_partial(self):
        archives = {BASE: BASE_ARCHIVE, HEAD: HEAD_ARCHIVE}
        with tempfile.TemporaryDirectory() as home:
            root = Path(home)
            folder = root / "factory/sources/refunds"
            interrupted = FixtureTransport(archives, interrupt=True)
            with self.assertRaises(pr_check.Rejected):
                self.stage(home, interrupted)
            self.assertFalse(any(folder.glob("*.tar.gz")) if folder.exists() else False)

            changed = pull()
            changed["head"] = {**changed["head"], "sha": "c" * 40}
            with self.assertRaises(pr_check.Rejected):
                self.stage(home, FixtureTransport(archives), reread=lambda: changed)
            self.assertFalse(any(folder.glob("*.tar.gz")) if folder.exists() else False)

            bad = template(base={"archive_sha256": "f" * 64})
            with self.assertRaises(pr_check.Rejected):
                self.stage(home, FixtureTransport(archives), spec=bad)

            folder.mkdir(parents=True)
            existing = folder / (BASE + ".tar.gz")
            existing.write_bytes(b"other-bytes")
            os.chmod(existing, 0o600)
            with self.assertRaises(pr_check.Rejected):
                self.stage(home, FixtureTransport(archives))
            self.assertEqual(existing.read_bytes(), b"other-bytes")
            existing.unlink()

            with self.assertRaises(pr_check.Rejected):
                self.stage(home, FixtureTransport(archives), spec=template(repo="../escape"))
            self.assertFalse((root / "escape").exists())

            partial = FixtureTransport(archives, fail_on=HEAD)
            with self.assertRaises(pr_check.Rejected) as raised:
                self.stage(home, partial)
            self.assertNotIn(MARKER, str(raised.exception))
            self.assertFalse((folder / (BASE + ".tar.gz")).exists())
            self.assertFalse((folder / (HEAD + ".tar.gz")).exists())

            redirect = FixtureTransport(archives, redirect="https://evil.example/" + MARKER)
            with self.assertRaises(pr_check.Rejected):
                self.stage(home, redirect)
            self.assertEqual(len(redirect.calls), 1)
            self.assertEqual(redirect.calls[0]["host"], pr_check.PINNED_HOST)
            source = Path(pr_check.__file__).read_text(encoding="utf-8")
            self.assertNotIn("tarfile", source)


def sign_receipt(folder, payload):
    key = Path(folder) / "receipt.pem"
    raw = Path(folder) / "payload.json"
    subprocess.check_call(["openssl", "genpkey", "-algorithm", "ED25519", "-out", str(key)],
                          stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    body = json.dumps(payload, separators=(",", ":"))
    raw.write_text(body)
    signature = subprocess.check_output(["openssl", "pkeyutl", "-sign", "-inkey", str(key), "-rawin", "-in", str(raw)])
    der = subprocess.check_output(["openssl", "pkey", "-in", str(key), "-pubout", "-outform", "DER"])
    public = der[-32:].hex()
    packet = {"payload": body, "signature": signature.hex(), "public_key": public}
    return packet, public


def receipt_payload(name, base, head, cleanup="clear", verdict="pass"):
    return {
        "kind": "useless.os/verification/v1",
        "job": name,
        "attempt": "a" * 64,
        "repo_id": 101,
        "change": 7,
        "base_revision": base,
        "base_archive": "b" * 64,
        "head_revision": head,
        "head_archive": "d" * 64,
        "suite": "refunds-v1",
        "version": "v3",
        "policy": "f" * 64,
        "dependency": "e" * 64,
        "runtime": "fixture",
        "requested_engine": "container",
        "observed_engine": "container",
        "attempt_number": 1,
        "verdict": verdict,
        "cleanup": cleanup,
        "completed": 1,
    }


class ScriptedDevice:
    def __init__(self, lose=False, match=True, revoked=False):
        self.lose = lose
        self.match = match
        self.revoked = revoked
        self.submits = []
        self.statuses = []

    def request(self, path):
        if self.revoked:
            raise RuntimeError("revoked " + MARKER)
        return {"tools": [{"name": "factory.submit"}, {"name": "factory.status"}, {"name": "sandbox.status"}]}

    def call(self, action, target=None, text=None):
        if self.revoked:
            raise RuntimeError("revoked " + MARKER)
        if action == "sandbox.status":
            return {"status": "connected", "jobs_eligible": True}
        if action == "factory.submit":
            self.submits.append((target, text))
            if self.lose:
                self.lose = False
                raise TimeoutError("lost " + MARKER)
            return {"name": target, "status": "completed", "verified": True, "cleanup": "clear"}
        if action == "factory.status":
            self.statuses.append((target, text))
            return {"name": target, "status": "completed", "verified": True, "cleanup": "clear",
                    "request_matches": self.match}
        raise RuntimeError("unexpected")


class PrQueueTests(unittest.TestCase):
    def binding(self, head=HEAD, base=BASE):
        payload = pull()
        payload["base"] = {**payload["base"], "sha": base}
        payload["head"] = {**payload["head"], "sha": head}
        return pr_check.normalize(APPROVED, 55, payload)

    def spec(self, binding):
        body = template()
        body["base"] = {"repo": "refunds", "revision": binding["base"], "archive_sha256": "b" * 64}
        body["head"] = {"repo": "refunds", "revision": binding["head"], "archive_sha256": "d" * 64}
        return body

    def place(self, home, name, packet):
        folder = Path(home) / "factory/verification/receipts"
        folder.mkdir(parents=True, exist_ok=True)
        path = folder / (name + ".json")
        path.write_text(json.dumps(packet))
        os.chmod(path, 0o600)

    def test_uos_g03_lost_reply_queries_the_original_job_once(self):
        binding = self.binding()
        name = pr_check.job_name(binding)
        device = ScriptedDevice(lose=True)
        with tempfile.TemporaryDirectory() as home:
            packet, public = sign_receipt(home, receipt_payload(name, binding["base"], binding["head"]))
            self.place(home, name, packet)
            result = pr_check.queue(device, home, binding, self.spec(binding), public)
            self.assertEqual(result["name"], name)
            self.assertTrue(result["verified"])
            self.assertEqual(len(device.submits), 1)
            self.assertEqual(device.statuses[0][0], name)
            self.assertEqual(json.loads(device.statuses[0][1]), result["request"])
            self.assertEqual(result["request"], {"verification": "change-17", "version": "v3", "isolation": "container"})
            journal = Path(home) / "factory/verification/journal" / (name + ".json")
            self.assertTrue(journal.is_file())
            self.assertNotIn(MARKER, journal.read_text())

    def test_uos_g03_rejects_mismatch_cleanup_revoked_token_stale_receipt_and_old_green(self):
        binding = self.binding()
        name = pr_check.job_name(binding)
        with tempfile.TemporaryDirectory() as home:
            packet, public = sign_receipt(home, receipt_payload(name, binding["base"], binding["head"]))
            self.place(home, name, packet)

            mismatch = ScriptedDevice(lose=True, match=False)
            with self.assertRaises(pr_check.Rejected):
                pr_check.queue(mismatch, home, binding, self.spec(binding), public)
            self.assertEqual(len(mismatch.submits), 1)

            dirty, dirty_key = sign_receipt(home, receipt_payload(name, binding["base"], binding["head"], cleanup="pending"))
            self.place(home, name, dirty)
            with self.assertRaises(pr_check.Rejected):
                pr_check.queue(ScriptedDevice(), home, binding, self.spec(binding), dirty_key)

            revoked = ScriptedDevice(revoked=True)
            with self.assertRaises(pr_check.Rejected) as raised:
                pr_check.queue(revoked, home, binding, self.spec(binding), public)
            self.assertNotIn(MARKER, str(raised.exception))
            self.assertEqual(revoked.submits, [])

            stale, stale_key = sign_receipt(home, receipt_payload(name, "9" * 40, binding["head"]))
            self.place(home, name, stale)
            with self.assertRaises(pr_check.Rejected):
                pr_check.queue(ScriptedDevice(), home, binding, self.spec(binding), stale_key)

            newer = self.binding(head="c" * 40)
            old = ScriptedDevice()
            with self.assertRaises(pr_check.Rejected):
                pr_check.queue(old, home, newer, self.spec(newer), public)
            self.assertEqual(old.submits[0][0], pr_check.job_name(newer))
            self.assertNotEqual(pr_check.job_name(newer), name)
            self.assertEqual(len(old.submits), 1)
