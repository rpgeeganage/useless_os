"""Offline checks for the verifier image recipe and inventory review."""
import importlib.util
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location("check_verifier_image", ROOT / "scripts/check_verifier_image.py")
checker = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(checker)


def inventory(**changes):
    data = {
        "packages": list(checker.PACKAGES),
        "files": [*checker.BINARIES, "/usr/lib/useless/trusted/llm.json", "/etc/ssl/certs/ca-certificates.crt"],
        "env": {"USELESS_HOME": checker.HOME, "USELESS_VERIFIER": "1", "USELESS_WEB_LISTEN": "0.0.0.0:8787"},
        "user": "10001:10001",
        "entrypoint": checker.recipe_entrypoint(),
        "command": [],
        "privileged": False,
        "capabilities": [],
        "mounts": [{"target": checker.HOME, "source": "operator-volume", "read_only": False}],
        "provisioning": "external-operator",
        "model": "none",
    }
    data.update(changes)
    return data


class VerifierImageTests(unittest.TestCase):
    def test_uos_a11_recipe_is_locked_minimal_and_externally_provisioned(self):
        recipe = (ROOT / "image/Dockerfile.verifier").read_text()
        builds = [line for line in recipe.splitlines() if "cargo build" in line]
        self.assertEqual(len(builds), 2)
        self.assertTrue(all("--locked" in line for line in builds))
        self.assertIn("--example verify_check", builds[1])
        self.assertIn(" ".join(checker.PACKAGES), recipe)
        self.assertIn("python3", checker.PACKAGES)
        self.assertIn("python3 -I -S -B", recipe)
        self.assertIn("/check/native/*.py", recipe)
        self.assertIn("COPY image/llm.core.json", recipe)
        self.assertIn("ENV USELESS_VERIFIER=1", recipe)
        self.assertIn("USER 10001:10001", recipe)
        for banned in ("chromium", "ffmpeg", "alsa", "entrypoint.sh", "bundle.sig", "models"):
            self.assertNotIn(banned, recipe)
        for line in recipe.splitlines():
            if line.startswith("COPY ") and "--from" not in line:
                self.assertTrue((ROOT / line.split()[1]).exists(), line)
        shell = checker.recipe_entrypoint()[2]
        self.assertNotIn(" init", shell)
        with tempfile.TemporaryDirectory() as empty:
            probe = subprocess.run(["/bin/sh", "-c", shell.replace(checker.HOME, empty)],
                                   capture_output=True, text=True)
        self.assertEqual(probe.returncode, 78)
        self.assertIn("operator provisioning", probe.stderr)

    def test_uos_a11_compliant_inventory_is_not_a_qualified_image(self):
        self.assertEqual(checker.review(inventory()), [])
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "inventory.json"
            path.write_text(json.dumps(inventory()))
            out = subprocess.run([sys.executable, "-B", str(ROOT / "scripts/check_verifier_image.py"), str(path)],
                                 capture_output=True, text=True, check=True)
        self.assertEqual(json.loads(out.stdout), {"manifest_ok": True, "problems": [], "image_qualified": False})

    def test_uos_a11_refuses_missing_binary_forbidden_package_privilege_and_secrets(self):
        base = inventory()
        cases = [
            ("missing_binary", {"files": base["files"][:1]}),
            ("unreviewed_packages", {"packages": [p if p != "python3" else "python3-minimal" for p in base["packages"]]}),
            ("forbidden_package", {"packages": [*base["packages"], "chromium"]}),
            ("forbidden_package", {"packages": [*base["packages"], "alsa-utils"]}),
            ("default_privilege", {"user": ""}),
            ("default_privilege", {"user": "0"}),
            ("default_privilege", {"privileged": True}),
            ("default_privilege", {"capabilities": ["SYS_ADMIN"]}),
            ("secret_file", {"files": [*base["files"], "/opt/server.key"]}),
            ("secret_file", {"files": [*base["files"], "/var/lib/useless/config.json"]}),
            ("secret_env", {"env": {**base["env"], "GITHUB_TOKEN": "x"}}),
            ("default_model", {"model": "llama"}),
            ("unauthenticated_listener", {"env": {}}),
            ("provisioning", {"provisioning": "automatic"}),
            ("startup", {"command": ["console"]}),
            ("mounts", {"mounts": [{"target": "/", "source": "/", "read_only": False}]}),
        ]
        for expected, change in cases:
            self.assertIn(expected, checker.review(inventory(**change)), change)
        self.assertEqual(checker.review({}), ["inventory_fields"])
