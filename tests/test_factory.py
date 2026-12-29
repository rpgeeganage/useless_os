"""Check the agent client against the published examples without a live gateway."""
import argparse
import hashlib
import os
import json
import subprocess
import sys
import tempfile
from pathlib import Path
import re
import unittest
from unittest.mock import patch

from examples.factory import events, isolation, issue, onboard, role, submit

GUIDE = (Path(__file__).resolve().parents[1] / "docs/SOFTWARE_FACTORY.md").read_text()


class Fixture:
    def __init__(self):
        self.calls = []
        self.tools = ["sandbox.status", "factory.solve", "factory.submit", "factory.status", "sandbox.run"]
        self.config = {"status": "connected", "backend": "openshell", "inline_python": True, "generate_python": True}

    def request(self, path):
        assert path == "/a2c/tools"
        return {"tools": [{"name": tool} for tool in self.tools]}

    def call(self, action, **args):
        self.calls.append((action, args))
        if action == "sandbox.status":
            return self.config
        if action == "factory.status":
            return {"status": "completed", "verified": True, "cleanup": "clear"}
        return {"status": "queued"}


class FactoryClientTests(unittest.TestCase):
    def test_catalog_covers_every_guide_with_real_skills_and_methods(self):
        root = Path(__file__).resolve().parents[1]
        client = root / "examples/factory/submit.py"
        catalog = json.loads(subprocess.check_output([sys.executable, "-B", client, "--tasks"], env={}))
        self.assertEqual(catalog, submit.tasks())
        one = subprocess.check_output([sys.executable, "-B", client, "--tasks", "github"], env={})
        self.assertEqual(json.loads(one), catalog["github"])
        guides = (root / "docs/FACTORY_HOWTOS.md").read_text()
        self.assertEqual([task["title"] for task in catalog.values()], re.findall("^## (.*)$", guides, re.M))
        actions = set(json.loads((root / "trusted/policy.json").read_text())["actions"])
        for task in catalog.values():
            for category, base in (("client", "skills"), ("device", "trusted/skills")):
                name = task[category]
                skill = (root / base / name / "SKILL.md").read_text()
                self.assertIn(f"name: {name}\n", skill)
            self.assertTrue(task["inputs"] and task["instruction"] and task["actions"])
            self.assertFalse(set(task["actions"]) - actions)

    def test_uos_n16_tasks_guides_and_skills_agree(self):
        root = Path(__file__).resolve().parents[1]
        read = lambda path: (root / path).read_text()
        catalog = submit.tasks()
        actions = set(json.loads(read("trusted/policy.json"))["actions"])
        guides = dict(re.findall(r"^## (.*)\n((?:(?!^## ).*(?:\n|$))*)", read("docs/FACTORY_HOWTOS.md"), re.M))
        source = read("src/factory/jobs/native.rs").split("const WORKFLOWS", 1)[1].split("\n];", 1)[0]
        workflows = {name: (re.findall(r'"([^"]+)"', r), re.findall(r'"([^"]+)"', w))
                     for name, r, w in re.findall(r'workflow!\(\s*"([^"]+)",\s*"[^"]+",\s*\[([^\]]*)\],\s*\[([^\]]*)\]', source)}
        self.assertEqual(list(workflows), [n for n, t in catalog.items() if t["onboard_scope"] == "workflow"])
        api = {name: (re.findall(r"`([^`]+)`", r), re.findall(r"`([^`]+)`", w))
               for name, r, w in re.findall(r"^\| `([^`]+)` \| (.*) \| (.*) \|$", read("docs/DEBIAN_AGENT_API.md")
                                            .split("## Typed workflows", 1)[1].split("\n## ", 1)[0], re.M)}
        self.assertEqual(api, workflows)
        handoff, index = read("docs/AGENT_HANDOFF.md"), read("docs/INDEX.md")
        read_only = {"factory.discover", "factory.onboard", "factory.status", "factory.jobs", "factory.metrics",
                     "factory.progress", "factory.artifacts", "sandbox.status"}
        for name, task in catalog.items():
            guide = guides[task["title"]]
            self.assertIn("> Check", guide, name)
            self.assertIn("> Stop", guide, name)
            self.assertFalse(set(task["actions"]) - actions, name)
            named = set(re.findall(r"`((?:factory|sandbox)\.[a-z]+)`", guide + task["instruction"]))
            self.assertFalse(named - actions, name)
            if name in ("runtime", "pool", "evidence", "metrics", "targets", "observability"):
                self.assertLessEqual(set(task["actions"]), read_only, name)
            if name not in workflows:
                continue
            reads, writes = workflows[name]
            self.assertEqual("factory.objective" in task["actions"], bool(writes), name)
            if not writes:
                self.assertLessEqual(set(task["actions"]), read_only, name)
                self.assertNotIn("do factory.objective", guide)
            listed = lambda ops: ", ".join(f"`{op}`" for op in ops) or "none"
            ops = f"Read ops: {listed(reads)}. Write ops: {listed(writes)}."
            client = read(f"skills/{task['client']}/SKILL.md")
            device = read(f"trusted/skills/{task['device']}/SKILL.md")
            for page in (guide, client, device):
                self.assertIn(f"`{name}` task", page, name)
                self.assertIn(ops, page, name)
            for action in task["actions"]:
                self.assertIn(f"`{action}`", client, name)
                self.assertIn(f"`{action}`", device, name)
            self.assertIn(f"[`{name}`](FACTORY_HOWTOS.md#", handoff)
            self.assertIn(f"[`{name}`](FACTORY_HOWTOS.md#", index)
            for action, body in re.findall(r"^do (factory\.[a-z]+) \S+ (\{.*\})$", guide, re.M):
                body = json.loads(body)
                if action == "factory.onboard":
                    self.assertEqual(set(body), {"ref"})
                    continue
                self.assertEqual(body["workflow"], name)
                allowed = writes if action == "factory.objective" else [*reads, "resume"]
                self.assertIn(body["op"], allowed, name)

    def test_uos_n16_private_check_examples_stay_current(self):
        root = Path(__file__).resolve().parents[1]
        pages = [root / "SKILL.md", *root.glob("docs/*.md"), *root.glob("skills/*/SKILL.md"),
                 *root.glob("trusted/skills/*/SKILL.md")]
        seen = 0
        for page in pages:
            text = page.read_text()
            for action, target, body in re.findall(r"(factory\.[a-z]+) (\S+) (\{\"verification\":[^}]*\})", text):
                seen += 1
                fields = set(json.loads(body))
                if action == "factory.onboard":
                    self.assertEqual(target, "private-check", page)
                    fields.discard("headroom")
                self.assertEqual(fields, {"verification", "version", "isolation"}, page)
            for target in re.findall(r"examples\.factory\.onboard (\S+) < reference\.json", text):
                self.assertEqual(target, "private-check", page)
            self.assertNotIn("isolation` set to `container`", text, page)
        self.assertGreaterEqual(seen, 3)

    def test_onboard_scopes_match_the_supported_task_inputs(self):
        catalog = submit.tasks()
        expected = {
            "program": "program rollout service backup maintenance application planning storage transfer",
            "pipeline": "repair quality model github",
            "incident": "incidents",
            "caller": "roles evidence pool metrics targets observability recovery",
            "runtime": "first-run sandbox solve runtime prepare templates build delivery isolation",
            "verification": "private-check",
            "workflow": "check-draft pr-check issue-proposal dependency-proposal review-eligibility study comparison host-evidence rollout-rehearsal recovery-rehearsal restore-rehearsal device-continuity infra-review",
        }
        self.assertEqual({name: scope for scope, names in expected.items() for name in names.split()},
                         {name: task["onboard_scope"] for name, task in catalog.items()})

    def test_issue_selection_and_github_errors(self):
        for value in ("team/tools#42", "https://github.com/team/tools/issues/42/"):
            self.assertEqual(issue.parse_issue(value), ("team/tools", 42))
        self.assertEqual(issue.parse_issue("42"), (None, 42))
        for value in ("OWNER/REPO#123", "https://github.com/owner/repo/issues/123", "../repo#42",
                      "https://elsewhere.invalid/team/tools/issues/42", "0", "https://github.com/team/tools/pull/42"):
            with self.assertRaises(argparse.ArgumentTypeError):
                issue.parse_issue(value)
        result = subprocess.run([sys.executable, "-B", "-m", "examples.factory.issue", "refunds", "OWNER/REPO#123"],
                                env={}, capture_output=True, text=True)
        self.assertEqual(result.returncode, 2)
        self.assertIn("placeholder", result.stderr)
        self.assertNotIn("Traceback", result.stderr)
        with patch.object(issue.subprocess, "check_output") as gh:
            gh.side_effect = subprocess.CalledProcessError(1, ["gh"], stderr=b"HTTP 404 secret")
            with self.assertRaisesRegex(RuntimeError, "HTTP 404") as problem:
                issue.read_issue("team/tools", 42)
            self.assertNotIn("secret", str(problem.exception))
            gh.side_effect = None
            gh.return_value = b'{"repository_url":"https://api.github.com/repos/team/other"}'
            with self.assertRaisesRegex(RuntimeError, "different repository"):
                issue.read_issue("team/tools", 42)

    def test_preflight_and_issue_are_scoped_before_github_read(self):
        device = Fixture()
        device.config.update(jobs_eligible=True, build=["python"])
        device.tools += ["factory.discover", "factory.execute", "factory.artifacts"]
        config = {"github": None, "builder": True, "build": "python", "publish": True}
        original = device.call
        def respond(action, **args):
            if action == "factory.discover":
                return {"pipelines": {"refunds": config}}
            return original(action, **args)
        device.call = respond
        with patch.object(issue, "read_issue", return_value={"state": "closed"}) as read, patch.object(issue, "run") as run:
            info = submit.preflight(device)
            self.assertFalse(info["blocked"])
            self.assertFalse(info["missing_actions"]["sandbox"])
            self.assertIn("factory.resume", info["missing_actions"]["recovery"])
            self.assertIn("github_source_required", info["pipelines"]["refunds"]["issue_blockers"])
            with self.assertRaisesRegex(RuntimeError, "local archive"):
                issue.repair(device, "refunds", None, 42)
            config.update(github="team/tools")
            with self.assertRaisesRegex(RuntimeError, "must match"):
                issue.repair(device, "refunds", None, 42, repo="team/other")
            with self.assertRaisesRegex(RuntimeError, "publication"):
                issue.repair(device, "refunds", None, 42, draft=True)
            device.tools.append("factory.publish")
            self.assertTrue(submit.preflight(device)["pipelines"]["refunds"]["draft_eligible"])
            device.config["status"] = "unavailable"
            with self.assertRaisesRegex(RuntimeError, "unavailable"):
                issue.repair(device, "refunds", None, 42)
            read.assert_not_called()
            device.config["status"] = "connected"
            with self.assertRaisesRegex(ValueError, "open issue"):
                issue.repair(device, "refunds", None, 42)
            read.assert_called_once_with("team/tools", 42)
            run.assert_not_called()
        self.assertEqual({method for method, args in device.calls}, {"sandbox.status"})

    def test_runtime_history_reads_only_caller_aggregates(self):
        device = Fixture()
        with patch.object(device, "call", return_value={"jobs":[]}) as call:
            self.assertEqual(submit.runtime_history(device), {"window":0,"runtimes":{}})
            call.assert_called_once_with("factory.jobs")
        row = {"jobs":1, "verified_clear":1, "cpu_usec":{"mean":0,"p95":0,"samples":1,"input":"private"}}
        response = {"jobs":[{"name":"private"}],"analytics":{"window":1,"runtimes":{"docker":row,"private":row}}}
        with patch.object(device, "call", return_value=response):
            result = submit.runtime_history(device)
            self.assertNotIn("private", json.dumps(result))
            self.assertEqual(result["runtimes"]["docker"]["cpu_usec"]["mean"], 0)
            self.assertIsNone(result["runtimes"]["docker"]["memory_peak_bytes"])
            row["cpu_usec"]["mean"] = False
            with self.assertRaisesRegex(RuntimeError, "measurement"):
                submit.runtime_history(device)
            del response["analytics"]
            with self.assertRaisesRegex(RuntimeError, "unavailable"):
                submit.runtime_history(device)

    def test_lifecycle_summary_and_evidence_boundaries(self):
        report = {"name":"private", "output":"private", "plan":"private", "error":"private", "stage":"test",
                  "steps":[{"status":"failed", "action":"test", "output":"private", "duration_ms":11}],
                  "language":"go", "test_only":True, "provision_retries":1, "session":{"id":"private"},
                  "resource_samples":[{"cpu_usec":0,"memory_peak_bytes":4096,"id":"private"},
                                      {"cpu_usec":"private"}, {"memory_peak_bytes":False}, None],
                  "agent_calls":2, "estimated_cost_micros":115}
        snapshot = submit.summary(report)
        self.assertNotIn("private", json.dumps(snapshot))
        self.assertEqual(snapshot["steps"][0]["duration_ms"], 11)
        self.assertEqual(snapshot["estimated_cost_micros"], 115)
        self.assertEqual(snapshot["language"], "go")
        self.assertIs(snapshot["test_only"], True)
        self.assertEqual(snapshot["provision_retries"], 1)
        self.assertEqual(snapshot["resource_samples"], [{"cpu_usec":0,"memory_peak_bytes":4096}])
        device = Fixture()
        with self.assertRaisesRegex(RuntimeError, "require a completed"):
            submit.collect_evidence(device, "demo")
        self.assertEqual([method for method, args in device.calls], ["factory.status"])
        good = {"status":"completed", "verified":True, "verification":"passed", "cleanup":"clear", "artifact_sha256":"a"}
        with patch.object(device, "call", side_effect=[good, {}, {}, {"artifact_sha256":"b"}, {}]):
            with self.assertRaisesRegex(RuntimeError, "differs"):
                submit.collect_evidence(device, "demo")

    def test_probe_stops_on_first_failure_and_only_uses_approved_runtime(self):
        device = Fixture()
        with patch.object(isolation, "run") as run:
            with self.assertRaisesRegex(RuntimeError, "inline Python"):
                isolation.check(device)
            run.assert_not_called()
            device.config.update(jobs_eligible=True)
            run.return_value = {"status":"completed", "verified":True, "cleanup":"pending", "backend":"openshell"}
            with self.assertRaisesRegex(RuntimeError, "probe-.*-first"):
                isolation.check(device)
            run.assert_called_once()
            run.return_value.update(cleanup="clear")
            result = isolation.check(device)
            self.assertEqual(len(set(result["jobs"])), 2)
            self.assertNotIn("no_ipv4_routes", result["passed"])
            self.assertIn("/proc/net/route", isolation.probe("kata")["python"])

    def test_role_plans_then_installs_identical_source_and_checks_the_handoff(self):
        device = Fixture()
        device.tools += ["factory.plan", "factory.install", "factory.run"]
        role_file = "reviewed role"
        plan = {"name": "reviewer", "kind": "role", "status": "ready", "model": "remote"}
        installed = {**plan, "status": "installed"}
        msg = {"role": "ROLE_USER", "metadata": {"useless": {"agent": "reviewer"}}, "parts": [{"text": "test"}]}
        handoff = {"status": "delegation_required", "path": "/a2a", "next": "SendMessage", "message": msg}
        original = device.request
        def respond(path, payload=None):
            if path == "/a2c/tools":
                return original(path)
            self.assertEqual(path, "/a2a")
            self.assertEqual(payload["method"], "SendMessage")
            message = payload["params"]["message"].copy()
            self.assertTrue(message.pop("messageId"))
            self.assertEqual(message, msg)
            return {"id":payload["id"], "jsonrpc":"2.0", "result":{"task":{
                "id":"review", "status":{"state":"TASK_STATE_COMPLETED"}, "artifacts":[{"parts":[{"text":"case"}]}]}}}
        with patch.object(device, "call", return_value=plan) as call:
            self.assertEqual(role.delegate(device, "reviewer", role_file), plan)
            call.assert_called_once()
        with patch.object(device, "call", side_effect=[plan, installed, handoff]) as call, patch.object(device, "request", side_effect=respond):
            answer = role.delegate(device, "reviewer", role_file, "test")
            self.assertEqual(answer["task_id"], "review")
            self.assertEqual([c.args[0] for c in call.call_args_list], ["factory.plan", "factory.install", "factory.run"])
            self.assertEqual(call.call_args_list[0].kwargs, call.call_args_list[1].kwargs)
        for replies in [[{**plan, "status":"already_installed"}], [{**plan, "model":"stub"}],
                        [plan, plan], [plan, installed, {**handoff, "path":"https://other.example/a2a"}],
                        [plan, installed, {**handoff, "message": {**msg, "parts":[]}}]]:
            with patch.object(device, "call", side_effect=replies), self.assertRaises(RuntimeError):
                role.delegate(device, "reviewer", role_file, "test")

    def test_onboard_rejects_downgrade_and_never_runs_discovered_code(self):
        check = {"task":"first-run", "ready":True, "isolation":"microvm", "backend":"docker",
                 "example":{"python":"untrusted"}}
        device = Fixture()
        with patch.object(device, "call", return_value=check), self.assertRaisesRegex(RuntimeError, "isolation"):
            submit.onboard(device, "first-run", "microvm")
        check["backend"] = "kata"
        result = {"name":"probe","verified":True,"status":"completed","cleanup":"clear","output":"42",
                  "isolation":"microvm","backend":"kata"}
        with patch.object(onboard, "run", return_value=result) as run:
            self.assertTrue(onboard.demo(device, "probe", check)["passed"])
            self.assertEqual(run.call_args.args[2], {"python":"print(6 * 7)","expect":"42","isolation":"microvm"})
            for key, value in (("backend","docker"),("isolation","managed"),("verified",False),
                               ("output","41"),("cleanup","unknown")):
                run.return_value = {**result,key:value}
                self.assertFalse(onboard.demo(device, "probe", check)["passed"])
        with patch.object(device,"call",return_value={"task":"sandbox", "ready":False, "isolation":"microvm", "blocked":["isolation_unavailable"]}) as call:
            with self.assertRaisesRegex(RuntimeError, "isolation_unavailable"):
                submit.run(device, "test", {"python":"pass","isolation":"microvm"}, 0)
            self.assertEqual([c.args[0] for c in call.call_args_list],["factory.onboard"])

    def test_requested_route_is_checked_on_acceptance_and_poll(self):
        device = Fixture()
        ready = {"task":"sandbox", "isolation":"container", "backend":"docker",
                 "status":"connected", "ready":True}
        queued = {"name":"one","isolation":"container","backend":"docker","status":"queued"}
        job = {"python":"pass","isolation":"container"}
        for reports in ([{**queued,"backend":"openshell"}],
                        [queued,{**queued,"name":"two","status":"completed"}],
                        [queued,{**queued,"isolation":"managed","status":"completed"}]):
            with patch.object(device,"call",side_effect=[ready,*reports]), patch.object(submit.time,"sleep"):
                with self.assertRaisesRegex(RuntimeError,"unexpected job or runtime"):
                    submit.run(device,"one",job,3)
        with self.assertRaises(ValueError):
            submit.run(device,"one",{**job,"isolation":[]},0)

    def test_explicit_issue_and_event_routes_precede_external_work(self):
        device = Fixture()
        with patch.object(issue, "onboard", return_value={"ready":False,"blocked":["isolation_unavailable"]}) as check, \
                patch.object(issue, "read_issue") as read, patch.object(issue, "run") as run:
            with self.assertRaisesRegex(RuntimeError,"isolation_unavailable"):
                issue.repair(device,"refunds",None,7,isolation="microvm")
            check.assert_called_once_with(device,"github","microvm","refunds")
            read.assert_not_called()
            run.assert_not_called()
        event = {"event":"alert", "id":"one", "signal":"test"}
        with patch.object(events, "run", return_value={"status":"queued"}) as run:
            original = events.forward(device,"refunds",event)
            routed = events.forward(device,"refunds",event,isolation="gateway")
            self.assertEqual(original["name"],routed["name"])
            self.assertEqual(run.call_args.args[2]["isolation"],"gateway")
            with self.assertRaises(ValueError):
                events.forward(device,"refunds",{**event,"isolation":"container"})

    def test_disabled_jobs_stop_before_submission(self):
        device = Fixture()
        device.config["jobs_eligible"] = False
        with self.assertRaisesRegex(RuntimeError, "unavailable"):
            submit.run(device, "example", {"python":"pass"}, 0)
        self.assertEqual(device.calls, [("sandbox.status", {})])

    def test_rejects_ambiguous_credentials(self):
        with patch.dict(os.environ, {"USELESS_OS_TOKEN_FILE":"unused", "USELESS_OS_PROFILE":"scout"}):
            with self.assertRaisesRegex(ValueError, "either"):
                submit.Device.from_env()

    def test_issue_requires_verified_evidence_and_explicit_authority(self):
        ticket = {"number": 27, "state": "open", "title": "Refunds", "body": "Include negative amounts."}
        digest = hashlib.sha256(b"change").hexdigest()
        config = {"github": "owner/repo", "builder": True, "publish": True, "workflow_sha256": "first"}
        result = {"status": "completed", "verified": True, "verification": "passed", "workflow_sha256": "first",
                  "cleanup": "clear", "artifact_sha256": digest}
        device = Fixture()
        def respond(action, **args):
            device.calls.append((action, args))
            if action == "factory.discover":
                return {"pipelines": {"refunds": config}}
            if action == "factory.publish":
                self.assertEqual(args["text"], digest)
                return {"draft": True}
            self.assertEqual(action, "factory.artifacts")
            if args["text"] == "patch":
                return {"patch": "change", "artifact_sha256": digest}
            return {"payload": json.dumps({"artifact_sha256": digest})}
        device.call = respond
        def attempt(**opts):
            return issue.repair(device, "refunds", ticket, 27, **opts)
        with patch.object(issue, "run", return_value=result):
            first = attempt(repo="owner/repo")
            self.assertNotIn("factory.publish", [a for a, _ in device.calls])
            self.assertEqual(first, attempt(repo="owner/repo"))
            config["workflow_sha256"] = "second"
            with self.assertRaises(RuntimeError):
                attempt(repo="owner/repo", draft=True)
            result["workflow_sha256"] = "second"
            next_job = attempt(repo="owner/repo", draft=True)
            self.assertNotEqual(first["job"], next_job["job"])
            self.assertTrue(next_job["publication"]["draft"])
            with self.assertRaises(RuntimeError):
                attempt(repo="other/repo", draft=True)
            config["publish"] = False
            with self.assertRaises(RuntimeError):
                attempt(repo="owner/repo", draft=True)
            config["publish"] = True
            result["artifact_sha256"] = "wrong"
            with self.assertRaises(RuntimeError):
                attempt(repo="owner/repo", draft=True)
            self.assertEqual(1, sum(a == "factory.publish" for a, _ in device.calls))
        for bad in ({"state": "closed"}, {"pull_request": {}}, {"number": 21}, {"body": "a"*4097}):
            with self.assertRaises(ValueError):
                issue.issue_goal({**ticket, **bad}, 27)

    def test_inventory_is_bounded_and_explicit_about_gaps(self):
        script = Path(__file__).resolve().parents[1] / "src/factory/managed/inventory.py"
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            def scan():
                return json.loads(subprocess.check_output([sys.executable, "-I", str(script), ""], cwd=root))
            self.assertTrue(scan()["partial"])
            (root / "go.mod").write_text("require (\n  example.com/log v1.0.0 // indirect\n)\n")
            (root / "requirements.txt").write_text("example==1.0\n")
            (root / "package-lock.json").write_text(json.dumps({"packages": {"node_modules/test": {"version": "2"}}}))
            self.assertFalse(scan()["partial"])
            self.assertEqual(len(scan()["packages"]), 3)
            (root / "Cargo.lock").write_text("not a lockfile")
            self.assertTrue(scan()["partial"])
            (root / "requirements.txt").write_text("".join(f"a{n}==1\n" for n in range(100)))
            self.assertEqual(96, len(scan()["packages"]))

    @patch("time.sleep")
    def test_guide_and_client_agree(self, _sleep):
        examples = [json.loads(block) for block in re.findall(r"```json\n(.*?)\n```", GUIDE, re.S)]
        start = next(item for item in examples if item.get("tool") == "sandbox.run")
        snippets = {
            "sandbox.run": json.loads(start["args"]["text"]),
            "factory.submit": next(item for item in examples if "source" in item),
            "factory.solve": next(item for item in examples if "goal" in item),
        }
        self.assertIn(f"do sandbox.run {start['args']['target']} {start['args']['text']}", GUIDE)
        for tool, job in snippets.items():
            with self.subTest(tool=tool):
                device = Fixture()
                report = submit.run(device, "answer-demo", job, 20)
                self.assertTrue(report["verified"])
                self.assertEqual([name for name, _ in device.calls], ["sandbox.status", tool, "factory.status"])
                self.assertEqual(json.loads(device.calls[1][1]["text"]), job)
                self.assertEqual(device.calls[2][1], {"target": "answer-demo"})

    def test_uses_selected_backend_without_overriding_caller_constraints(self):
        job = {"source": {"repo": "local:example"}, "task": "demo"}
        for backend in ("openshell", "docker", "kata"):
            device = Fixture()
            device.config["backend"] = backend
            submit.run(device, "example", job, 0)
            self.assertEqual(json.loads(device.calls[1][1]["text"])["source"]["backend"], backend)
            self.assertNotIn("backend", job["source"])
        with self.assertRaisesRegex(RuntimeError, "does not match"):
            submit.run(device, "wrong", {"source": {"backend": "openshell"}}, 0)
        self.assertEqual(device.calls[-1][0], "sandbox.status")

    def test_pipeline_and_incident_do_not_use_inline_python(self):
        device = Fixture()
        device.tools.extend(["factory.execute", "factory.event"])
        device.config.update(inline_python=False, generate_python=False)
        for tool, fields in [("factory.execute", {"goal": "repair"}), ("factory.event", {"event": "alert", "signal": "wrong total"})]:
            job = {"pipeline": "refunds", **fields}
            submit.run(device, "fix", job, 0)
            self.assertEqual(device.calls[-1][0], tool)
            self.assertEqual(json.loads(device.calls[-1][1]["text"]), job)

    def test_incident_redelivery_keeps_the_original_name_and_never_publishes(self):
        device = Fixture()
        device.tools.append("factory.event")
        event = {"event": "alert", "id": "incident-123", "signal": "Failed"}
        first = events.forward(device, "refunds", event)
        self.assertEqual(first, events.forward(device, "refunds", event))
        self.assertNotEqual(first, events.forward(device, "other", event))
        self.assertNotIn("incident-123", json.dumps(device.calls))
        with self.assertRaises(ValueError):
            events.forward(device, "refunds", {**event, "publish": True})
        self.assertEqual({name for name, _ in device.calls}, {"factory.event", "sandbox.status"})

    def test_resume_never_resubmits(self):
        device = Fixture()
        submit.run(device, "existing", None, 0)
        self.assertEqual(device.calls, [("factory.status", {"target": "existing"})])

    def test_missing_permission_or_opt_in_stops_submission(self):
        device = Fixture()
        device.tools.remove("factory.submit")
        with self.assertRaises(RuntimeError):
            submit.run(device, "missing", {"source": {}}, 0)
        self.assertFalse(device.calls)
        device.config.update(inline_python=False, generate_python=False)
        for job in [{"goal": "write an adder"}, {"python": "print(42)"}]:
            with self.assertRaises(RuntimeError):
                submit.run(device, "disabled", job, 0)
        self.assertEqual(device.calls, [("sandbox.status", {})] * 2)

    def test_token_transport_requires_loopback_or_https(self):
        for url in ["http://example.org", "https://user@example.org", "https://example.org/prefix"]:
            with self.assertRaises(ValueError):
                submit.Device(url, "example")
        for url in ["http://127.0.0.1:8787", "https://example.org"]:
            submit.Device(url, "example")

    def test_distinct_poll_ids(self):
        device = submit.Device("http://127.0.0.1:8787", "example")
        def reply(path, payload):
            return {"type":"TOOL_RESULT", "status":"success", "output":"{}",
                    "session_id":payload["session_id"], "tool_call_id":payload["tool_call_id"]}
        with patch.object(device, "request", return_value=reply("/a2c", {"session_id":"other","tool_call_id":"old"})):
            with self.assertRaisesRegex(RuntimeError, "unmatched"):
                device.call("factory.status", target="work")
        with patch.object(device, "request", side_effect=reply) as request:
            for _ in range(2):
                device.call("factory.status", target="work")
        first, second = (call.args[1] for call in request.call_args_list)
        self.assertEqual(first["session_id"], second["session_id"])
        self.assertNotEqual(first["tool_call_id"], second["tool_call_id"])

    def test_uos_a03_client_discovers_submits_and_reconnects_without_a_browser(self):
        job = submit.verification_request("change-17", "v3")
        self.assertEqual(submit.route(job), ("factory.submit", "verification"))
        self.assertEqual(submit.route({"source": {"repo": "local"}, "task": "check", "expect": "42"})[0], "factory.submit")
        device = Fixture()
        device.tools.extend(["factory.onboard", "factory.discover"])
        calls = []

        def call(action, **args):
            calls.append((action, args))
            if action == "factory.discover":
                return {"verification": {"submit": "factory.submit"}}
            if action == "factory.onboard":
                return {"task": "verification", "ready": True, "blocked": [], "isolation": "container"}
            if action == "factory.submit":
                raise RuntimeError("lost reply")
            if action == "factory.status":
                return {"name": "check-17", "status": "completed", "verified": True, "cleanup": "clear",
                        "verification": True, "request_matches": True}
            if action == "sandbox.status":
                return device.config
            return {"status": "queued"}

        with patch.object(device, "call", side_effect=call):
            report = submit.run(device, "check-17", job, 0)
        self.assertEqual(report["status"], "completed")
        self.assertEqual([name for name, _ in calls], ["factory.discover", "factory.onboard", "factory.submit", "factory.status"])
        self.assertEqual(calls[-1][1]["text"], json.dumps(job, separators=(",", ":")))
        self.assertNotIn("cases", json.dumps(report))

    def test_uos_a03_preflight_does_not_submit_and_denial_hides_cases(self):
        job = submit.verification_request("change-17", "v3")
        device = Fixture()
        device.tools.extend(["factory.onboard", "factory.discover"])
        calls = []

        def blocked(action, **args):
            calls.append(action)
            if action == "factory.discover":
                return {"verification": {"submit": "factory.submit"}}
            if action == "factory.onboard":
                return {"task": "verification", "ready": False, "blocked": ["missing_isolation"], "isolation": "managed"}
            raise AssertionError(action)

        with patch.object(device, "call", side_effect=blocked), self.assertRaisesRegex(RuntimeError, "preflight"):
            submit.run(device, "check-17", job, 0)
        self.assertEqual(calls, ["factory.discover", "factory.onboard"])
        denied = Fixture()
        with patch.object(denied, "call", side_effect=AssertionError("no call")), self.assertRaisesRegex(RuntimeError, "permissions"):
            submit.run(denied, "check-17", job, 0)

    def test_uos_n01_verification_reconnect_requires_the_original_request(self):
        job = submit.verification_request("change-17", "v3")
        device = Fixture()
        device.tools.extend(["factory.onboard", "factory.discover"])
        calls = []

        def call(action, **args):
            calls.append(action)
            if action == "factory.discover":
                return {"verification": {"submit": "factory.submit"}}
            if action == "factory.onboard":
                return {"task": "verification", "ready": True, "blocked": [], "isolation": "container"}
            if action == "factory.submit":
                raise TimeoutError("lost")
            return {"name": "check-17", "status": "completed", "verified": True, "cleanup": "clear",
                    "verification": True, "request_matches": False}

        with patch.object(device, "call", side_effect=call), self.assertRaisesRegex(RuntimeError, "original"):
            submit.run(device, "check-17", job, 0)
        self.assertEqual(calls.count("factory.submit"), 1)
        with self.assertRaises(ValueError):
            submit.route({**job, "headroom": True})
        report = {"status": "completed", "verified": True, "verification": True, "cleanup": "pending"}
        self.assertEqual(submit.completion(report, 0), ("cleanup_required", 2))
