"""Offline tests for the client. tests/web.rs covers live pairing and revocation."""

from contextlib import redirect_stdout
import io
import json
import os
from pathlib import Path
import re
import shlex
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
import agent_setup as client
import agent_docker as docker

URL = "http://127.0.0.1:8787"
DEVICE = "d" * 64
REV = "a" * 40
IMAGE = "sha256:" + "b" * 64


class SkillTests(unittest.TestCase):
    def test_skill_routes_and_examples_match_client_parser(self):
        entry = (ROOT / "SKILL.md").read_text()
        guides = sorted((ROOT / "skills").glob("*/SKILL.md"))
        self.assertTrue(guides)
        for guide in guides:
            self.assertIn(f"]({guide.relative_to(ROOT)})", entry)
            self.assertTrue(guide.read_text().startswith(f"---\nname: {guide.parent.name}\ndescription: "))
        pages = [ROOT / "SKILL.md", ROOT / "docs" / "AGENT_SETUP.md", *guides]
        checked = set()
        for page in pages:
            for line in page.read_text().splitlines():
                match = re.search(r"python3 -B scripts/agent_setup\.py ([^`]+)", line)
                if match:
                    with patch.object(sys, "argv", ["agent_setup.py", *shlex.split(match[1])]):
                        checked.add(client.cli().command)
        self.assertEqual(checked, {"plan", "docker", "connect", "tools", "a2c", "a2a",
                                   "status", "report", "events"})


def card(device=DEVICE):
    return {"name": "Useless OS", "useless": {"mode": "core", "auth_required": True,
            "pairing": {"device_id": device, "version": 1, "approval": "local"}}}


class AgentTests(unittest.TestCase):
    def setUp(self):
        home = tempfile.TemporaryDirectory()
        self.addCleanup(home.cleanup)
        self.enterContext(patch.dict(os.environ, {"HOME": home.name, "UOS_CALLER_TOKEN": "operator",
                                                "UOS_EVAL_TOKEN": "uev_" + "1" * 64}))
        self.path = Path(home.name) / ".config" / "useless-os" / "scout.json"

    def run_cli(self, command="connect", *flags, code=1, url=URL, profile="scout"):
        argv = ["agent_setup.py", command, "--profile", profile, "--url", url, *flags]
        buf = io.StringIO()
        with patch.object(sys, "argv", argv), redirect_stdout(buf):
            self.assertEqual(client.main(), code, buf.getvalue())
        text = buf.getvalue()
        self.assertNotIn("uac_", text)
        self.assertNotIn("uev_", text)
        return json.loads(text)

    @patch("agent_setup.discover")
    def test_factory_reuses_only_the_verified_device(self, discover):
        self.path.parent.mkdir(parents=True, mode=0o700)
        state = dict(url=URL, profile="scout", device=DEVICE, caller="uac_" + "a" * 64)
        self.path.write_text(json.dumps(state))
        self.path.chmod(0o600)
        with self.assertRaisesRegex(client.SetupError, "credentials_required"):
            client.factory_caller("scout")
        state["caller_verified"] = True
        self.path.write_text(json.dumps(state))
        with self.assertRaisesRegex(client.SetupError, "profile_mismatch"):
            client.factory_caller("scout", "https://other.example")
        discover.assert_not_called()
        discover.return_value = card()["useless"]
        self.assertEqual(client.factory_caller("scout"), (URL, state["caller"]))
        discover.return_value = card("a" * 64)["useless"]
        with self.assertRaisesRegex(client.SetupError, "device_changed"):
            client.factory_caller("scout")
        self.path.chmod(0o644)
        with self.assertRaisesRegex(client.SetupError, "unsafe_profile"):
            client.factory_caller("scout")

    def test_origin_validation(self):
        for url in ["https://host.example", "http://localhost:8000", URL, "http://[::1]:8787"]:
            self.assertEqual(client.origin(url + "/"), url)
        for url in ["http://192.0.2.1", "http://127.0.0.1.example", "https://user:pw@host",
                    "http://foo@localhost", "https://host?token", "https://host/path",
                    "https://host#fragment", "http://[::1", "http://localhost:99999",
                    "file:///tmp/test", "https://host\n"]:
            with self.assertRaises(client.SetupError, msg=url):
                client.origin(url)

    @patch("agent_setup.http.client.HTTPConnection")
    def test_no_redirect_or_echo(self, connection):
        response = connection.return_value.getresponse.return_value
        response.status = 302
        result = self.run_cli()
        self.assertEqual(result["status"], "http_302")
        connection.assert_called_once()
        self.assertFalse(self.path.exists())
        response.status = 200
        response.read.return_value = b'{"message":"secret-credential"}'
        with self.assertRaisesRegex(client.SetupError, "unsafe_response"):
            client.request(URL, "/a2c/tools", "secret-credential")

    @patch("agent_setup.request")
    def test_renew_pending_request_without_replacing_credentials(self, request):
        request.return_value = card()
        with patch("agent_setup.time.time", return_value=100):
            first = self.run_cli("connect", "--evaluation", code=2)
        saved = json.loads(self.path.read_text())
        self.assertEqual(self.path.stat().st_mode & 0o777, 0o600)
        self.assertEqual(self.path.parent.stat().st_mode & 0o777, 0o700)
        self.assertNotEqual(saved["caller"], saved["reader"])
        self.assertIn(client.fingerprint(saved["caller"]), first["operator_args"])
        request.side_effect = [card(), client.HttpError(401)]
        with patch("agent_setup.time.time", return_value=710):
            second = self.run_cli("connect", "--evaluation", code=2)
        self.assertEqual(first["operator_args"].replace("--expires-at 700", "--expires-at 1310"),
                         second["operator_args"])
        self.assertEqual(json.loads(self.path.read_text())["caller"], saved["caller"])

    @patch("agent_setup.request")
    def test_wrong_target_never_receives_credentials(self, request):
        request.return_value = card()
        self.run_cli(code=2)
        request.reset_mock()
        self.assertEqual(self.run_cli(url="https://other.example")["status"], "profile_mismatch")
        request.assert_not_called()
        request.return_value = card("a" * 64)
        self.assertEqual(self.run_cli()["status"], "device_changed")
        request.assert_called_once_with(URL, "/.well-known/agent-card.json")

    @patch("agent_setup.request")
    def test_refuse_insecure_or_corrupt_profiles(self, request):
        self.path.parent.mkdir(mode=0o700, parents=True)
        self.path.symlink_to("nowhere")
        self.assertEqual(self.run_cli()["status"], "unsafe_profile")
        self.path.unlink()
        self.path.write_text("{}")
        self.path.chmod(0o644)
        self.assertEqual(self.run_cli()["status"], "unsafe_profile")
        self.path.chmod(0o600)
        self.assertEqual(self.run_cli()["status"], "invalid_profile_state")
        self.assertEqual(self.run_cli(profile="a;pwd")["status"], "invalid_profile")
        request.assert_not_called()

    @patch("agent_setup.request")
    def test_legacy_reader_can_work_without_caller_or_profile(self, request):
        old = card()
        del old["useless"]["pairing"]
        request.return_value = old
        self.assertEqual(self.run_cli()["status"], "existing_credentials_required")
        request.side_effect = [old, {"events": 4}]
        self.assertEqual(self.run_cli("report", "--from-env", "--since", "7d", code=0), {"events": 4})
        request.assert_called_with(URL, "/eval/v1/report?since=7d", os.environ["UOS_EVAL_TOKEN"])
        self.assertFalse(self.path.exists())

    @patch("agent_setup.request")
    def test_operator_credential_refused_before_action(self, request):
        request.side_effect = [card(), {"auth": True}]
        self.assertEqual(self.run_cli("a2c", "--from-env")["status"], "named_caller_required")
        self.assertEqual(request.call_count, 2)

    @patch("agent_setup.request")
    def test_no_write_on_missing_capability(self, request):
        catalog = {"protocol_version": "0.2.0", "role": "body", "tools": [{"name": "time.read"}]}
        request.side_effect = [card(), client.HttpError(403), catalog]
        result = self.run_cli("connect", "--from-env", "--probe")
        self.assertEqual(result["status"], "missing_tools")
        self.assertEqual(request.call_count, 3)

    @patch("agent_setup.request")
    def test_mismatched_readback_never_triggers_delete(self, request):
        actions = []

        def reply(url, path, token=None, body=None):
            if path == "/.well-known/agent-card.json":
                return card()
            if path == "/api/status":
                raise client.HttpError(403)
            if path == "/a2c/tools":
                return {"role": "body", "protocol_version": "0.2.0",
                        "tools": [{"name": name} for name in ("time.read", "file.write",
                                                            "file.read", "file.delete")]}
            if path == "/a2a":
                return {"id": body["id"], "jsonrpc": "2.0", "result": {"tasks": []}}
            actions.append(body["tool"])
            return dict(body, type="TOOL_RESULT", status="success", output="different")

        request.side_effect = reply
        result = self.run_cli("connect", "--from-env", "--probe")
        self.assertEqual(result["status"], "readback_failed")
        self.assertRegex(result["possible_probe"], r"^uos-check-[0-9a-f]{32}\.txt$")
        self.assertEqual(actions, ["time.read", "file.write", "file.read"])


class DockerTests(unittest.TestCase):
    def setUp(self):
        self.enterContext(patch.object(docker, "revision", return_value=REV))
        self.enterContext(patch.object(docker, "local_engine", return_value="linux/arm64"))
        self.build = self.enterContext(patch.object(docker, "build", return_value=IMAGE))
        self.port = self.enterContext(patch.object(docker, "check_port"))
        self.run_command = self.enterContext(patch.object(docker, "run", return_value=""))
        self.info = self.enterContext(patch.object(docker, "inspect"))
        self.volumes = {"useless-scout-" + key: path for key, path in docker.MOUNTS.items()}
        self.container = {
            "Image": IMAGE, "Config": {"Labels": {docker.LABEL: REV}},
            "Mounts": [{"Type": "volume", "Name": k, "Destination": v, "RW": True}
                       for k, v in self.volumes.items()],
            "HostConfig": {"PortBindings": {"8787/tcp": [{"HostIp": "127.0.0.1", "HostPort": "8787"}]},
                           "Privileged": False},
            "State": {"Running": True},
        }
        self.resources = {"container": self.container, "volume": {"Labels": {docker.LABEL: REV}},
                          "image": {"Id": IMAGE, "Architecture": "arm64", "Os": "linux",
                                    "Config": {"Labels": {"org.opencontainers.image.revision": REV,
                                                         "useless.profile": "development",
                                                         "useless.model": "none"}}}}
        self.info.side_effect = lambda kind, name: self.resources[kind]

    def test_installs_immutable_image_and_rechecks_without_mutations(self):
        first = docker.provision("scout", 8787, REV)
        run = self.run_command.call_args.args
        self.assertIn("127.0.0.1:8787:8787", run)
        self.assertEqual(run.count("--mount"), 2)
        self.assertEqual(run[-2:], (IMAGE, "web"))
        self.assertNotIn("--privileged", run)
        self.run_command.reset_mock()
        self.run_command.side_effect = ["useless-scout", "\n".join(self.volumes)]
        self.assertEqual(docker.provision("scout", 8787, REV), first)
        self.build.assert_called_once()
        self.assertEqual(self.run_command.call_count, 2)

    def test_refuses_foreign_volumes_and_revision_drift(self):
        self.run_command.side_effect = ["", "useless-scout-home"]
        with self.assertRaisesRegex(client.SetupError, "existing_volumes"):
            docker.provision("scout", 8787, REV)
        with self.assertRaisesRegex(client.SetupError, "check_port_and_revision"):
            docker.provision("scout", 8787, "b" * 40)
        self.build.assert_not_called()

    def test_port_in_use_before_build_or_after_build(self):
        self.port.side_effect = [client.SetupError("port_unavailable"), None, client.SetupError("port_unavailable")]
        for attempt in range(2):
            with self.assertRaisesRegex(client.SetupError, "port_unavailable"):
                docker.provision("scout", 8787, REV)
            self.assertEqual(self.build.call_count, attempt)
        self.assertEqual(self.run_command.call_count, 4)

    def test_refuses_public_or_stopped_container(self):
        self.run_command.side_effect = ["useless-scout", ""] * 2
        self.container["State"]["Running"] = False
        with self.assertRaisesRegex(client.SetupError, "container_stopped"):
            docker.provision("scout", 8787, REV)
        self.container["HostConfig"]["PortBindings"]["8787/tcp"][0]["HostIp"] = "0.0.0.0"
        with self.assertRaisesRegex(client.SetupError, "container_mismatch"):
            docker.provision("scout", 8787, REV)
        self.build.assert_not_called()

    def test_image_revision_must_match_before_volume_creation(self):
        self.resources["image"]["Config"]["Labels"]["org.opencontainers.image.revision"] = "unknown"
        with self.assertRaisesRegex(client.SetupError, "image_mismatch"):
            docker.provision("scout", 8787, REV)
        self.assertEqual(self.run_command.call_count, 2)
