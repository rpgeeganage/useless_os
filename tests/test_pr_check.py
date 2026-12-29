"""Same-repository pull request intake uses captured metadata only."""
import copy
import hashlib
import json
import os
import subprocess
import sys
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
            restarted = ScriptedDevice()
            self.assertEqual(pr_check.queue(restarted, home, binding, self.spec(binding), public), result)
            self.assertEqual(restarted.submits, [])
            self.assertEqual(restarted.statuses, device.statuses)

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


class CheckTransport:
    def __init__(self, lose=False, matches=None):
        self.lose = lose
        self.matches = matches
        self.created = []
        self.lookups = []
        self.writes = []
        self.merges = []
        self.saved = {}

    def lookup(self, identity):
        self.lookups.append(identity)
        if self.matches is not None:
            return list(self.matches)
        item = self.saved.get(identity)
        return [] if item is None else [item]

    def create(self, body):
        self.created.append(body)
        self.saved[body["external_id"]] = dict(body)
        if self.lose:
            self.lose = False
            raise TimeoutError("lost " + MARKER)
        return dict(body)


class PrAdvisoryTests(unittest.TestCase):
    def setUp(self):
        self.approved = {**APPROVED, "app_id": 9}
        self.binding = pr_check.normalize(self.approved, 55, pull())
        self.app = {"id": 9}

    def publish(self, transport, decision, home, reread=None):
        return pr_check.publish_check(
            transport, self.approved, 55, self.app, self.binding, decision,
            reread or (lambda: pull()), home,
        )

    def test_uos_g04_green_and_red_checks_stay_advisory_and_duplicate_events_write_once(self):
        transport = CheckTransport()
        with tempfile.TemporaryDirectory() as home:
            green = self.publish(transport, {
                "authenticated": True, "verified": True, "verdict": "pass", "cleanup": "clear",
            }, home)
            again = self.publish(transport, {
                "authenticated": True, "verified": True, "verdict": "pass", "cleanup": "clear",
            }, home)
            self.assertEqual(green, again)
            self.assertEqual(green["conclusion"], "success")
            self.assertEqual(set(green), set(pr_check.PUBLIC_CHECK))
            self.assertEqual(len(transport.created), 1)
            self.assertEqual(transport.writes, [])
            self.assertEqual(transport.merges, [])
        for decision, field, expected in (
            ({"authenticated": True, "verified": False, "verdict": "fail", "cleanup": "clear"}, "conclusion", "failure"),
            ({"authenticated": True, "verified": False, "verdict": "pending", "cleanup": "unknown"}, "status", "pending"),
            ({"authenticated": True, "verified": False, "verdict": "inconclusive", "cleanup": "clear"}, "conclusion", "inconclusive"),
        ):
            with tempfile.TemporaryDirectory() as home:
                result = self.publish(CheckTransport(), decision, home)
                self.assertEqual(result[field], expected)

    def test_uos_g04_pending_completes_once_and_new_base_never_inherits_success(self):
        transport = pr_check.RecordingChecks()
        with tempfile.TemporaryDirectory() as home:
            decision = {"authenticated": True, "verified": False, "verdict": "pending", "cleanup": "unknown"}
            pending = self.publish(transport, decision, home)
            green = self.publish(transport, {**decision, "verified": True, "verdict": "pass", "cleanup": "clear"}, home)
            self.assertEqual(green["external_id"], pending["external_id"])
            self.assertEqual(green["conclusion"], "success")
            self.assertEqual(len(transport.created), 1)
            moved = pull()
            moved["base"] = {**moved["base"], "sha": "9" * 40}
            binding = pr_check.normalize(self.approved, 55, moved)
            red = pr_check.publish_check(transport, self.approved, 55, self.app, binding,
                                         {**decision, "verdict": "fail", "cleanup": "clear"}, lambda: moved, home)
            self.assertNotEqual(green["external_id"], red["external_id"])
            self.assertEqual(red["conclusion"], "failure")
            self.assertEqual(len(transport.created), 2)

    def test_uos_g04_reconciles_lost_create_and_refuses_ambiguous_or_moved_head(self):
        with tempfile.TemporaryDirectory() as home:
            lost = CheckTransport(lose=True)
            saved = self.publish(lost, {
                "authenticated": True, "verified": True, "verdict": "pass", "cleanup": "clear",
            }, home)
            self.assertEqual(saved["conclusion"], "success")
            self.assertEqual(len(lost.created), 1)

            ambiguous = CheckTransport(matches=[
                {"external_id": "a", "head": HEAD, "status": "completed", "conclusion": "success"},
                {"external_id": "b", "head": HEAD, "status": "completed", "conclusion": "success"},
            ])
            with self.assertRaises(pr_check.Rejected):
                self.publish(ambiguous, {
                    "authenticated": True, "verified": True, "verdict": "pass", "cleanup": "clear",
                }, home)
            self.assertEqual(ambiguous.created, [])

            moved = pull()
            moved["head"] = {**moved["head"], "sha": "c" * 40}
            forced = CheckTransport()
            with self.assertRaises(pr_check.Rejected) as raised:
                self.publish(forced, {
                    "authenticated": True, "verified": True, "verdict": "pass", "cleanup": "clear",
                }, home, reread=lambda: moved)
            self.assertEqual(forced.created, [])
            self.assertNotIn(MARKER, str(raised.exception))

            claimed = CheckTransport()
            with self.assertRaises(pr_check.Rejected):
                self.publish(claimed, {
                    "authenticated": False, "verified": True, "verdict": "pass", "cleanup": "clear",
                }, home)
            self.assertEqual(claimed.created, [])
            self.assertEqual(claimed.writes, [])
            self.assertEqual(claimed.merges, [])


class FixtureHttp:
    def __init__(self, responses):
        self.responses = list(responses)
        self.calls = []

    def request(self, method, host, path, body=None, deadline=None, authorization=None):
        self.calls.append({
            "method": method, "host": host, "path": path, "deadline": deadline,
            "authorization": authorization, "body": body,
        })
        return self.responses.pop(0)


class PrAdapterTests(unittest.TestCase):
    def config(self, reporting=False):
        return {
            "host": pr_check.API_HOST,
            "repo_id": 101,
            "number": 7,
            "head": HEAD,
            "reporting": reporting,
            "contract": "reviewed",
        }

    def credential(self, folder, mode=0o600):
        path = Path(folder) / "token"
        path.write_text("install-token")
        os.chmod(path, mode)
        return path

    def test_uos_g05_adapter_reads_only_pinned_pull_and_check_paths(self):
        client = FixtureHttp([
            {"status": 200, "body": {
                "number": 7, "state": "open", "base": {"sha": BASE}, "head": {"sha": HEAD},
                "body": MARKER, "html_url": "https://example.invalid/" + MARKER,
            }},
            {"status": 200, "body": {"check_runs": [{"id": 1, "head_sha": HEAD}]}},
        ])
        with tempfile.TemporaryDirectory() as home:
            adapter = pr_check.HttpAdapter(client, self.config(), self.credential(home))
            viewed = adapter.request("GET", "/repos/101/pulls/7")
            checks = adapter.request("GET", "/repos/101/commits/" + HEAD + "/check-runs")
            self.assertEqual(set(viewed), set(pr_check.PR_FIELDS))
            self.assertNotIn(MARKER, str(viewed))
            self.assertEqual(len(checks["check_runs"]), 1)
            self.assertEqual([call["path"] for call in client.calls], [
                "/repos/101/pulls/7",
                "/repos/101/commits/" + HEAD + "/check-runs",
            ])
            self.assertTrue(all(call["host"] == pr_check.API_HOST for call in client.calls))
            self.assertTrue(all(call["deadline"] == pr_check.API_DEADLINE for call in client.calls))
            self.assertTrue(all(call["authorization"] == "install-token" for call in client.calls))
            dry = pr_check.dry_run(self.config())
            self.assertEqual(dry["calls"], 0)
            self.assertFalse(dry["reporting"])

    def test_uos_g05_refuses_expiry_rate_limit_ambiguity_redirect_and_query_token(self):
        with tempfile.TemporaryDirectory() as home:
            cred = self.credential(home)
            cases = [
                ({"status": 401, "body": {}}, "GET", "/repos/101/pulls/7"),
                ({"status": 429, "body": {}}, "GET", "/repos/101/pulls/7"),
                ({"status": 200, "body": {"check_runs": [{"id": 1}, {"id": 2}]}}, "GET", "/repos/101/commits/" + HEAD + "/check-runs"),
                ({"status": 302, "redirect": "https://evil.example/" + MARKER, "body": {}}, "GET", "/repos/101/pulls/7"),
            ]
            for response, method, path in cases:
                client = FixtureHttp([response])
                adapter = pr_check.HttpAdapter(client, self.config(), cred)
                with self.assertRaises(pr_check.Rejected) as raised:
                    adapter.request(method, path)
                self.assertNotIn("install-token", str(raised.exception))
                self.assertNotIn(MARKER, str(raised.exception))
                self.assertEqual(len(client.calls), 1)
            client = FixtureHttp([])
            adapter = pr_check.HttpAdapter(client, self.config(), cred)
            with self.assertRaises(pr_check.Rejected):
                adapter.request("GET", "/repos/101/pulls/7?access_token=install-token")
            self.assertEqual(client.calls, [])
            blocked = pr_check.HttpAdapter(FixtureHttp([]), self.config(reporting=False), cred)
            with self.assertRaises(pr_check.Rejected):
                blocked.request("POST", "/repos/101/check-runs", {"name": "check"})
            journal = Path(home) / "journal.json"
            journal.write_text(json.dumps(adapter.calls))
            self.assertNotIn("install-token", journal.read_text())


class PrPilotTests(unittest.TestCase):
    def test_uos_g06_dry_run_needs_no_credential_and_sends_nothing(self):
        with tempfile.TemporaryDirectory() as home:
            config = Path(home) / "operator.json"
            config.write_text(json.dumps({
                "host": pr_check.API_HOST, "repo_id": 101, "number": 7, "head": HEAD,
            }))
            proc = subprocess.run(
                [sys.executable, "-B", str(Path(pr_check.__file__)), "--config", str(config)],
                cwd=Path(__file__).resolve().parents[1],
                capture_output=True,
                text=True,
                env={"PATH": os.environ.get("PATH", "")},
            )
            self.assertEqual(proc.returncode, 0, proc.stderr)
            result = json.loads(proc.stdout)
            self.assertEqual(result["mode"], "dry-run")
            self.assertEqual(result["calls"], 0)
            self.assertFalse(result["reporting"])
            self.assertNotIn("token", proc.stdout.lower())

    def test_uos_g06_rehearsal_keeps_distinct_receipts_across_restart_and_repair(self):
        with tempfile.TemporaryDirectory() as home:
            first = pr_check.rehearse(home)
            second = pr_check.rehearse(home)
            self.assertEqual(first["failed"]["verdict"], "fail")
            self.assertEqual(first["passed"]["verdict"], "pass")
            self.assertNotEqual(first["failed"]["id"], first["passed"]["id"])
            self.assertNotEqual(first["failed"]["head"], first["passed"]["head"])
            self.assertTrue(first["delayed"])
            self.assertTrue(first["restart_reused"])
            self.assertTrue(first["stale_base_rejected"])
            self.assertEqual(first["calls"], 0)
            self.assertGreaterEqual(first["interventions"], 1)
            self.assertEqual(second["passed"]["id"], first["passed"]["id"])
            docs = (Path(__file__).resolve().parents[1] / "docs/PR_VERIFICATION.md").read_text()
            for phrase in (
                "advisory",
                "not a required merge check",
                "private",
                "authoring time",
                "Unsupported dependencies",
                "escalation owner",
                "Disable reporting",
            ):
                self.assertIn(phrase, docs)


class ReviewEligibilityTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.pull = pull()
        self.binding = pr_check.normalize(APPROVED, 55, self.pull)
        name = pr_check.job_name(self.binding)
        packet, key = sign_receipt(folder.name, receipt_payload(name, BASE, HEAD))
        self.packet = packet
        self.policy = {"repo_id": 101, "verifier_key": key, "version": "v3", "required_ci": ["unit"],
                       "classes": {"src/": ["owner"], "docs/": []}, "sensitive": ["src/auth/"],
                       "reviewers": ["owner", "peer", "author"], "required_reviews": 1, "max_age": 100}
        self.review = {"reviewer": "owner", "state": "approved", "head": HEAD, "base": BASE, "at": 950}
        self.evidence = {"base": BASE, "head": HEAD, "author": "author", "files": ["src/app.py"],
                         "receipt": json.dumps(packet).encode(), "verified_at": 950,
                         "ci": [{"name": "unit", "head": HEAD, "conclusion": "success", "at": 950}],
                         "reviews": [self.review], "override": False, "uncertain": False}

    def decide(self, reread=None, policy=None, **changes):
        from unittest import mock
        with mock.patch.object(pr_check, "publish_check") as publish, \
                mock.patch.object(pr_check.HttpAdapter, "request") as request:
            result = pr_check.review_eligibility(APPROVED, 55, self.binding, policy or self.policy,
                                                 {**self.evidence, **changes}, reread or (lambda: self.pull), 1000)
        self.assertEqual(publish.call_count + request.call_count, 0)
        self.assertIs(result["merge_authority"], False)
        self.assertNotIn(MARKER, json.dumps(result))
        return result

    def test_uos_b04_small_change_is_ready_for_review(self):
        reads = []
        result = self.decide(reread=lambda: reads.append(1) or self.pull)
        self.assertEqual(result["decision"], "ready_for_review")
        self.assertEqual((result["base"], result["head"], result["writes"], len(reads)), (BASE, HEAD, 0, 2))

    def test_uos_b04_advanced_or_incomplete_evidence_is_not_ready(self):
        for side in ("head", "base"):
            moved = copy.deepcopy(self.pull)
            moved[side]["sha"] = "c" * 40
            self.assertEqual(self.decide(reread=lambda: moved)["reason"], "stale_revision")
            sequence = iter([self.pull, moved])
            self.assertEqual(self.decide(reread=lambda: next(sequence))["reason"], "stale_revision")
        forged = json.dumps({**self.packet, "signature": "0" * 128}).encode()
        ci = self.evidence["ci"][0]
        cases = [
            ("review_missing", {"reviews": []}),
            ("review_missing", {"reviews": [{**self.review, "reviewer": "author"}]}),
            ("review_missing", {"reviews": [{**self.review, "reviewer": "peer"}]}),
            ("stale_review", {"reviews": [{**self.review, "head": "c" * 40}]}),
            ("changes_requested", {"reviews": [self.review, {**self.review, "reviewer": "peer", "state": "changes_requested"}]}),
            ("override_present", {"override": True, "reviews": []}),
            ("override_present", {"override": True}),
            ("uncertain_evidence", {"uncertain": True}),
            ("uncertain_evidence", {"ci": MARKER}),
            ("sensitive_path", {"files": ["src/auth/" + MARKER]}),
            ("sensitive_path", {"files": [".github/workflows/ci.yml"]}),
            ("unclassified_change", {"files": [MARKER]}),
            ("unclassified_change", {"files": ["src/../auth"]}),
            ("expired_evidence", {"verified_at": 800}),
            ("expired_evidence", {"reviews": [{**self.review, "at": 800}]}),
            ("verdict_required", {"receipt": forged}),
            ("verdict_required", {"receipt": None}),
            ("ci_missing", {"ci": []}),
            ("ci_failed", {"ci": [{**ci, "conclusion": "failure"}]}),
        ]
        for reason, change in cases:
            self.assertEqual(self.decide(**change)["reason"], reason, change)
        self.assertEqual(self.decide(policy={"repo_id": 101})["reason"], "risk_policy_required")


class PrRepairTests(unittest.TestCase):
    def test_uos_n01_reopened_journal_submits_once_and_old_success_expires(self):
        helper = PrQueueTests()
        binding = helper.binding()
        name = pr_check.job_name(binding)
        with tempfile.TemporaryDirectory() as home:
            packet, public = sign_receipt(home, receipt_payload(name, BASE, HEAD))
            helper.place(home, name, packet)
            first = ScriptedDevice()
            self.assertTrue(pr_check.queue(first, home, binding, helper.spec(binding), public)["verified"])
            again = ScriptedDevice()
            self.assertTrue(pr_check.queue(again, home, binding, helper.spec(binding), public)["verified"])
            self.assertEqual(len(first.submits) + len(again.submits), 1)
            for moved in (helper.binding(base="9" * 40), helper.binding(head="8" * 40)):
                other = pr_check.job_name(moved)
                self.assertNotEqual(other, name)
                helper.place(home, other, packet)
                with self.assertRaisesRegex(pr_check.Rejected, "receipt"):
                    pr_check.queue(ScriptedDevice(), home, moved, helper.spec(moved), public)
                stale = ScriptedDevice()
                with self.assertRaisesRegex(pr_check.Rejected, "binding"):
                    pr_check.queue(stale, home, moved, helper.spec(binding), public)
                self.assertEqual(stale.submits, [])

    def test_uos_n01_pending_check_completes_once_and_cli_reporting_stays_off(self):
        approved = {**APPROVED, "app_id": 9}
        binding = pr_check.normalize(approved, 55, pull())
        transport = pr_check.RecordingChecks()
        completed = []
        original = transport.complete
        transport.complete = lambda body: completed.append(body) or original(body)
        pending = {"authenticated": True, "verified": False, "verdict": "pending", "cleanup": "unknown"}
        done = {**pending, "verified": True, "verdict": "pass", "cleanup": "clear"}
        with tempfile.TemporaryDirectory() as home:
            def publish(decision, target=binding, current=None):
                return pr_check.publish_check(transport, approved, 55, {"id": 9}, target, decision,
                                              lambda: current or pull(), home)
            publish(pending)
            publish(done)
            publish(done)
            self.assertEqual((len(transport.created), len(completed)), (1, 1))
            for side in ("base", "head"):
                moved = pull()
                moved[side] = {**moved[side], "sha": "7" * 40}
                with self.assertRaisesRegex(pr_check.Rejected, "changed"):
                    publish(done, current=moved)
                fresh = pr_check.normalize(approved, 55, moved)
                self.assertEqual(publish(pending, fresh, moved)["status"], "pending")
            config = Path(home) / "operator.json"
            config.write_text(json.dumps({"host": pr_check.API_HOST, "repo_id": 101, "number": 7,
                                          "head": HEAD, "reporting": True}))
            proc = subprocess.run([sys.executable, "-B", pr_check.__file__, "--config", str(config), "--report"],
                                  capture_output=True, text=True, env={"PATH": os.environ.get("PATH", "")})
            self.assertNotEqual(proc.returncode, 0)
            self.assertIn("reporting stays disabled", proc.stderr)
            self.assertEqual(proc.stdout, "")
