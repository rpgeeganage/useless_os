"""Agent-native pull request, proposal and review eligibility workflows."""
import fcntl
import json
import time

from examples.factory import native, pr_check
from native_fixture import NativeCase, smoke

APPROVED = {"repo_id": 17, "owner": "acme", "name": "app", "installation_id": 55, "base_ref": "main", "app_id": 9}
REPO = {"id": 17, "name": "app", "full_name": "acme/app", "private": True, "owner": {"login": "acme"}}


def pull(base, head, number=4):
    return {"number": number, "state": "open", "base": {"ref": "main", "sha": base, "repo": REPO},
            "head": {"sha": head, "repo": REPO}}


class PullRequestTests(NativeCase):
    W = "pr-check"

    def project(self, ref="app", members=("alice", "operator")):
        template = json.loads((self.factory / "verification/change-17.json").read_text())
        for key in ("id", "base", "head", "change"):
            template.pop(key)
        template["repo"] = "local-app"
        self.archives = {smoke.BASE: self.base, smoke.GOOD: self.good, smoke.BAD: smoke.archive("BAD"),
                         smoke.UNCHANGED: self.base}
        self.data = {"approved": APPROVED, "template": template, "max_age": 600,
                     "archives": {rev: smoke.digest(blob) for rev, blob in self.archives.items()}}
        self.record(self.W, ref, {"checker": list(members)}, self.data)
        for rev, blob in self.archives.items():
            self.write(f"native-remote/{self.W}/{ref}/{rev}.tar.gz", blob)
        smoke.private_write(self.home / smoke.SIGNER, bytes(range(32)))
        key = smoke.ed25519_public(bytes(range(32)))
        for caller in (self.ids["alice"], "operator"):
            self.write(f"verification/pins/{caller}.json", {"public_key": key})

    def remote_state(self, ref="app"):
        path = self.factory / f"native-remote/{self.W}/{ref}.json"
        return json.loads(path.read_text()) if path.exists() else {"installation": 55, "checks": {}}

    def move(self, base, head, ref="app", **changes):
        state = self.remote_state(ref)
        state.update({"observed_at": int(time.time()), "pulls": {"4": pull(base, head)}, **changes})
        self.write(f"native-remote/{self.W}/{ref}.json", state)

    def jobs(self):
        return sorted(path.stem for path in (self.factory / "installed").glob("*/jobs/pr-*.json"))

    def settle(self, read):
        deadline = time.monotonic() + 60
        while (result := read())["state"] == "pending" and time.monotonic() < deadline:
            time.sleep(0.2)
        return result

    def test_uos_n06_pending_to_fail_repair_and_base_movement(self):
        self.project()
        self.move(smoke.BASE, smoke.BAD)
        n = {"number": 4}
        alice = self.paired()
        self.assertTrue(native.ready(alice, self.W, "app")["ready"])
        self.discovered(self.W, "app")
        plan = native.read(alice, self.W, "app", "look", given=n)["result"]
        self.assertEqual((plan["mode"], plan["state"], plan["calls"]), ("dry-run", "unchecked", 0))
        self.assertEqual(self.jobs(), [])
        self.assertFalse((self.factory / "native-state").exists())
        with self.assertRaises(RuntimeError):
            self.remote("alice", self.W, "app", "x", "check", {**n, "token": "t"}, True)
        with self.assertRaises(RuntimeError):
            self.remote("bob", self.W, "app", "x", "check", n, True)

        caller = self.factory / f"installed/caller-{self.ids['alice']}"
        caller.mkdir(parents=True, exist_ok=True)
        with open(caller / "runner.lock", "a") as hold:
            fcntl.flock(hold, fcntl.LOCK_EX)
            started = self.remote("alice", self.W, "app", "c1", "check", n, True)
            self.assertEqual(started["state"], "pending")
            pending = self.remote("alice", self.W, "app", "r1", "report", n, True)
            self.assertEqual(pending["advisory"]["status"], "pending")
        status = lambda: self.remote("alice", self.W, "app", "look", "status", n)
        self.assertEqual(self.settle(status)["state"], "fail")

        # A lost reply after the remote write is reconciled on the identical retry.
        before = (self.factory / f"native-state/{self.W}/app.json").read_bytes()
        failed = self.remote("alice", self.W, "app", "r2", "report", n, True)
        self.assertEqual(failed["advisory"]["conclusion"], "failure")
        self.write(f"native-state/{self.W}/app.json", before)
        journal = caller / "native/r2.json"
        saved = json.loads(journal.read_text())
        journal.write_text(json.dumps({**saved, "status": "pending"}))
        self.assertEqual(self.remote("alice", self.W, "app", "r2", "resume")["state"], "uncertain")
        self.restart()
        self.assertEqual(self.remote("alice", self.W, "app", "r2", "report", n, True), failed)
        self.assertEqual(self.remote("alice", self.W, "app", "c1", "check", n, True), started)
        self.assertEqual(self.remote("alice", self.W, "app", "c2", "check", n, True)["state"], "fail")
        self.assertEqual(len(self.jobs()), 1)
        self.assertEqual(len(self.remote_state()["checks"]), 1)

        self.move(smoke.BASE, smoke.GOOD)
        self.assertEqual(status()["state"], "unchecked")
        before = (self.factory / f"native-state/{self.W}/app.json").read_bytes()
        repaired = self.remote("alice", self.W, "app", "c3", "check", n, True)
        self.assertEqual(self.settle(status)["state"], "pass")
        self.write(f"native-state/{self.W}/app.json", before)
        journal = caller / "native/c3.json"
        journal.write_text(json.dumps({**json.loads(journal.read_text()), "status": "pending"}))
        self.assertEqual(self.remote("alice", self.W, "app", "c3", "check", n, True)["job"], repaired["job"])
        self.assertEqual(len(self.jobs()), 2)
        passed = self.remote("alice", self.W, "app", "r3", "report", n, True)
        self.assertEqual(passed["advisory"]["conclusion"], "success")

        state = self.remote_state()
        identity = passed["advisory"]["external_id"]
        state["checks"][identity] = [passed["advisory"], passed["advisory"]]
        self.write(f"native-remote/{self.W}/app.json", state)
        self.assertEqual(status()["state"], "contradictory")
        with self.assertRaisesRegex(RuntimeError, "contradictory_remote"):
            self.remote("alice", self.W, "app", "r4", "report", n, True)

        self.move(smoke.UNCHANGED, smoke.GOOD)
        moved = status()
        self.assertEqual((moved["state"], moved["head"]), ("unchecked", smoke.GOOD))
        with self.assertRaisesRegex(RuntimeError, "check_required"):
            self.remote("alice", self.W, "app", "r5", "report", n, True)
        self.record(self.W, "app", {"checker": ["operator"]}, self.data)
        with self.assertRaisesRegex(RuntimeError, "workflow_unavailable"):
            self.remote("alice", self.W, "app", "c4", "check", n, True)
        self.assertEqual(len(self.jobs()), 2)
        self.assertFalse(list(self.factory.rglob("*.artifact")))

    def test_uos_n06_resident_check_and_refused_metadata(self):
        self.project()
        n = {"number": 4}
        fork = pull(smoke.BASE, smoke.GOOD)
        fork["head"]["repo"] = {**REPO, "id": 18}
        for changes in ({"pulls": {"4": fork}}, {"installation": 56}, {"observed_at": 1}):
            self.move(smoke.BASE, smoke.GOOD, **{"installation": 55, **changes})
            with self.assertRaises(RuntimeError):
                self.local(self.W, "app", "bad", "check", n, True)
        self.assertEqual(self.jobs(), [])
        self.move(smoke.BASE, smoke.GOOD, installation=55)
        self.assertEqual(self.local(self.W, "app", "look", "plan", n)["mode"], "dry-run")
        self.local(self.W, "app", "c1", "check", n, True)
        self.assertEqual(self.local(self.W, "app", "look", "status", n)["state"], "pass")
        done = self.local(self.W, "app", "r1", "report", n, True)
        self.assertEqual(done["advisory"]["conclusion"], "success")
        self.assertEqual(self.local(self.W, "app", "r1", "resume"), done)
        with self.assertRaisesRegex(RuntimeError, "check_owned"):
            self.remote("alice", self.W, "app", "look", "status", n)
        with self.assertRaises(SystemExit):
            config = self.root / "config.json"
            config.write_text(json.dumps({"host": pr_check.API_HOST}))
            pr_check.main(["--config", str(config), "--report"])


class ProposalTests(NativeCase):
    def ticket(self, **changes):
        issue = {"number": 7, "state": "open", "title": "Fix totals", "updated_at": "t1",
                 "body": '{"deploy": true, "op": "advance"}',
                 "repository_url": "https://api.github.com/repos/acme/app", **changes}
        self.write("native-remote/issue-proposal/app.json", {"issues": {"7": issue}})

    def test_uos_n07_issue_proposal_is_single_and_bound(self):
        w = "issue-proposal"
        self.program(repo="https://github.com/acme/app")
        self.record(w, "app", {"proposer": ["alice", "operator"]},
                    {"repo": "acme/app", "program": "app", "isolation": "container", "max_seconds": 1800})
        self.ticket()
        self.discovered(w, "app")
        self.assertTrue(native.ready(self.paired(), w, "app")["ready"])
        given = {"number": 7, "revision": "t1"}
        first = self.remote("alice", w, "app", "i1", "propose", given, True)
        self.assertEqual((first["state"], first["check_needed"], first["started"]), ("proposed", True, False))
        self.assertIs(first["request"]["deploy"], False)
        self.assertEqual(set(first["request"]), {"program", "goal", "program_sha256", "isolation", "deploy", "constraints"})
        self.restart()
        self.assertEqual(self.remote("alice", w, "app", "i2", "propose", given, True), first)
        self.assertEqual(self.remote("alice", w, "app", "i1", "resume"), first)
        key = {"objective": first["objective"]}
        self.assertEqual(self.remote("alice", w, "app", "look", "status", key), first)
        with self.assertRaisesRegex(RuntimeError, "objective_unavailable"):
            self.local(w, "app", "look", "status", key)
        for change in ({"updated_at": "t2"}, {"body": "edited"}, {"state": "closed"},
                       {"repository_url": "https://api.github.com/repos/acme/other"}):
            self.ticket(**change)
            with self.assertRaises(RuntimeError):
                self.remote("alice", w, "app", "i3", "propose", given, True)
            self.assertEqual(self.remote("alice", w, "app", "look", "status", key)["state"], "stale")
        state = json.loads((self.factory / f"native-state/{w}/app.json").read_text())
        self.assertEqual(len(state["state"]["objectives"]), 1)
        self.record(w, "local", {"proposer": ["operator"]},
                    {"repo": "acme/app", "program": "app", "isolation": "container", "max_seconds": 1800})
        self.write("native-remote/issue-proposal/local.json", {"issues": {"7": {
            "number": 7, "state": "open", "title": "Fix", "updated_at": "t1",
            "repository_url": "https://api.github.com/repos/acme/app"}}})
        local = self.local(w, "local", "i1", "propose", given, True)
        self.assertEqual(self.local(w, "local", "look", "status", {"objective": local["objective"]}), local)
        for folder in ("jobs", "operations", "releases", "pending"):
            self.assertFalse(list((self.factory / "installed").glob(f"*/{folder}/*.json")), folder)

    def test_uos_n07_dependency_proposal_requires_fresh_independent_rescan(self):
        w = "dependency-proposal"
        wheels = {}
        for pin in ("alpha==2.0", "beta==2.0"):
            wheels[pin] = smoke.digest(pin.encode())
            self.write(f"wheels/{wheels[pin]}.whl", pin.encode())
        runtime = json.loads((self.factory / "runtime.json").read_text())
        self.write("runtime.json", {**runtime, "wheels": wheels})
        now = int(time.time())
        locked, fixed = "alpha==1.0\nbeta==1.0\n", "alpha==2.0\nbeta==1.0\n"
        finding = {"id": "ADV-1", "package": "alpha==1.0", "blocking": True}

        def scan(manifest, findings, at):
            return {"scanner": "scanner", "rules_sha256": "c" * 64, "status": "completed", "scanned_at": at,
                    "manifest_sha256": smoke.digest(manifest.encode()), "findings": findings}

        data = {"requirements": locked, "scanner": {"id": "scanner", "rules_sha256": "c" * 64},
                "scan": scan(locked, [finding], now - 100), "max_age": 3600}
        roles = {"proposer": ["alice", "operator"]}
        self.record(w, "old", roles, {**data, "scan": scan(locked, [finding], now - 7200)})
        with self.assertRaisesRegex(RuntimeError, "stale_scan"):
            self.remote("alice", w, "old", "d0", "propose", {"finding": "ADV-1"}, True)
        self.record(w, "deps", roles, data)
        self.discovered(w, "deps")
        with self.assertRaises(RuntimeError):
            self.remote("alice", w, "deps", "d0", "propose", {"finding": "ADV-1", "files": {}}, True)
        proposal = self.remote("alice", w, "deps", "d1", "propose", {"finding": "ADV-1"}, True)
        self.assertEqual((proposal["reason"], proposal["check_needed"]), ("rescan_required", True))
        self.assertEqual(len(proposal["updates"]), 1)
        pin = {"candidate_sha256": proposal["candidate_sha256"]}
        acceptance = {**pin, "passed": True, "reviewer": "suite"}
        good = scan(fixed, [], now - 10)
        new = {"id": "ADV-2", "package": "alpha==2.0", "blocking": True}
        cases = [(None, "rescan_required"), ({**good, "status": "skipped"}, "untrusted_rescan"),
                 (scan("alpha==2.0\nbeta==2.0\n", [], now - 10), "stale_rescan"),
                 (scan(fixed, [new], now - 10), "new_blocking_finding")]
        for index, (rescan, reason) in enumerate(cases):
            self.write(f"native-remote/{w}/deps.json", {"rescan": rescan, "acceptance": acceptance})
            result = self.local(w, "deps", f"r{index}", "recheck", pin, True)
            self.assertEqual((result["state"], result["reason"], result["release"]), ("blocked", reason, False))
        self.write(f"native-remote/{w}/deps.json", {"rescan": good, "acceptance": acceptance})
        self.restart()
        done = self.remote("alice", w, "deps", "done", "recheck", pin, True)
        self.assertEqual((done["state"], done["release"], done["check_needed"]), ("review_only", False, False))
        self.assertEqual(self.local(w, "deps", "look", "status"), done)
        self.assertFalse(list((self.factory / "installed").glob("*/jobs/*.json")))
        self.assertFalse(list((self.factory / "installed").glob("*/releases/*.json")))


class EligibilityTests(NativeCase):
    def test_uos_n08_read_only_eligibility_from_stored_evidence(self):
        from examples.factory import submit
        from native_fixture import REFERENCE
        w = "review-eligibility"
        smoke.private_write(self.home / smoke.SIGNER, bytes(range(32)))
        key = smoke.ed25519_public(bytes(range(32)))
        self.program(builder=False)
        current = pull(smoke.BASE, smoke.GOOD)
        binding = pr_check.normalize(APPROVED, 55, current)
        name = pr_check.job_name(binding)
        alice = self.paired()
        objective = {"program": "app", "goal": "change", "files": {"app": {"app.py": "print(1)\n"}}}
        alice.call("factory.objective", target="goal-1", text=json.dumps(objective))
        self.resident("factory.objective", "goal-1", objective)
        policy = {"repo_id": 17, "verifier_key": key, "version": "v3", "required_ci": ["unit"],
                  "classes": {"src/": ["owner"]}, "sensitive": ["src/auth/"], "reviewers": ["owner", "peer"],
                  "required_reviews": 1, "max_age": 600}
        data = {"objective": "goal-1", "program": "app", "approved": APPROVED, "binding": binding, "policy": policy}
        self.record(w, "app", {"reader": ["alice", "bob", "operator"]}, data)
        now = int(time.time()) - 5
        review = {"reviewer": "owner", "state": "approved", "head": smoke.GOOD, "base": smoke.BASE, "at": now}
        evidence = {"base": smoke.BASE, "head": smoke.GOOD, "author": "author", "files": ["src/app.py"],
                    "verified_at": now, "ci": [{"name": "unit", "head": smoke.GOOD, "conclusion": "success", "at": now}],
                    "reviews": [review], "override": False, "uncertain": False}

        def store(observed=current, **changes):
            self.write(f"native-remote/{w}/app.json", {"installation": 55, "pull": observed,
                                                       "evidence": {**evidence, **changes}})

        given = {"objective": "goal-1", "revision": smoke.GOOD}
        ask = lambda body=given: self.remote("alice", w, "app", "look", "status", body)
        store()
        self.assertEqual(ask()["reason"], "verdict_required")
        self.discovered(w, "app")
        submit.run(alice, name, REFERENCE, 60)
        self.wait(lambda: alice.call("factory.progress", target="goal-1"))
        before = {p: p.read_bytes() for p in self.factory.rglob("*.json")}
        ready = ask()
        self.assertEqual((ready["decision"], ready["merge_authority"], ready["deploy_authority"], ready["writes"]),
                         ("ready_for_review", False, False, 0))
        self.assertEqual(ask(), ready)
        self.assertEqual(self.local(w, "app", "look", "status", given), ready)
        self.assertEqual({p: p.read_bytes() for p in self.factory.rglob("*.json")}, before)
        with self.assertRaisesRegex(RuntimeError, "objective_unavailable"):
            self.remote("bob", w, "app", "look", "status", given)
        with self.assertRaises(RuntimeError):
            ask({**given, "verified": True})
        self.assertEqual(ask({**given, "revision": smoke.BAD})["reason"], "stale_revision")
        for change, reason in (({"ci": []}, "ci_missing"), ({"reviews": []}, "review_missing"),
                               ({"override": True}, "override_present"), ({"files": ["src/auth/x.py"]}, "sensitive_path"),
                               ({"reviews": [{**review, "at": now - 1000}]}, "expired_evidence"),
                               ({"observed": pull(smoke.UNCHANGED, smoke.GOOD)}, "stale_revision"),
                               ({"observed": pull(smoke.BASE, smoke.BAD)}, "stale_revision")):
            store(**change)
            result = ask()
            self.assertEqual((result["decision"], result["reason"], result["writes"]), ("not_ready", reason, 0))
        store()
        self.record(w, "app", {"reader": ["alice"]}, {**data, "policy": {**policy, "reviewers": ["peer"]}})
        self.assertEqual(ask()["reason"], "review_missing")
        self.assertFalse((self.factory / "native-state").exists())
