#!/usr/bin/env python3
"""Offline review of a verifier image inventory and startup configuration."""
import json
import re
import sys
from pathlib import Path, PurePosixPath

ROOT = Path(__file__).resolve().parents[1]
PACKAGES = ("ca-certificates", "curl", "docker-cli", "python3-minimal")
BINARIES = ("/usr/local/bin/useless", "/usr/local/bin/verify_check")
HOME = "/var/lib/useless"
FIELDS = {"packages", "files", "env", "user", "entrypoint", "command", "privileged",
          "capabilities", "mounts", "provisioning", "model"}
FORBIDDEN = ("chromium", "firefox", "alsa", "pulseaudio", "pipewire", "espeak", "ffmpeg",
             "sudo", "doas", "openssh-server")
SECRET = re.compile(r"(?i)(\.key$|\.pem$|/\.env(\..*)?$|/secrets?(/|$)|credentials|/id_(rsa|ed25519)"
                    r"|auth\.hash$|web\.token$|callers\.json$|bundle\.sig$)")
SECRET_ENV = re.compile(r"(?i)(token|secret|password|passphrase|credential|api_key|private)")


def recipe_entrypoint(path=ROOT / "image/Dockerfile.verifier"):
    for line in Path(path).read_text().splitlines():
        if line.startswith("ENTRYPOINT "):
            return json.loads(line.removeprefix("ENTRYPOINT "))
    raise ValueError("entrypoint")


def _strings(value):
    return isinstance(value, list) and all(isinstance(item, str) for item in value)


def review(inventory):
    if not isinstance(inventory, dict) or set(inventory) != FIELDS:
        return ["inventory_fields"]
    if not all(_strings(inventory[k]) for k in ("packages", "files", "entrypoint", "command", "capabilities")):
        return ["inventory_fields"]
    env = inventory["env"]
    if not isinstance(env, dict) or not all(isinstance(v, str) for v in env.values()):
        return ["inventory_fields"]
    problems = []
    files = {str(PurePosixPath(name)) for name in inventory["files"]}
    if any(binary not in files for binary in BINARIES):
        problems.append("missing_binary")
    packages = {name.lower() for name in inventory["packages"]}
    if any(word in name for name in packages for word in FORBIDDEN):
        problems.append("forbidden_package")
    if packages != set(PACKAGES):
        problems.append("unreviewed_packages")
    private = [name for name in files if not name.startswith(("/etc/ssl/", "/usr/share/ca-certificates/"))]
    if any(SECRET.search(name) or name.startswith(HOME + "/") for name in private):
        problems.append("secret_file")
    if any(name.endswith((".gguf", ".bin")) or "/models/" in name for name in files) or inventory["model"] != "none":
        problems.append("default_model")
    if any(SECRET_ENV.search(name) for name in env):
        problems.append("secret_env")
    if inventory["user"] != "10001:10001" or inventory["privileged"] is not False or inventory["capabilities"]:
        problems.append("default_privilege")
    if env.get("USELESS_VERIFIER") != "1":
        problems.append("unauthenticated_listener")
    if inventory["entrypoint"] != recipe_entrypoint() or inventory["command"]:
        problems.append("startup")
    if inventory["provisioning"] != "external-operator":
        problems.append("provisioning")
    mounts = [{"target": HOME, "source": "operator-volume", "read_only": False}]
    if inventory["mounts"] != mounts:
        problems.append("mounts")
    return problems


def main(argv=None):
    argv = sys.argv[1:] if argv is None else argv
    if len(argv) != 1:
        print("usage: check_verifier_image.py INVENTORY", file=sys.stderr)
        return 2
    try:
        problems = review(json.loads(Path(argv[0]).read_text()))
    except (OSError, ValueError):
        problems = ["unreadable_inventory"]
    print(json.dumps({"manifest_ok": not problems, "problems": problems, "image_qualified": False}))
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
