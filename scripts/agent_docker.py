"""Provision one local Core container from a reviewed commit. No replacement or deletion."""

import json
import os
import platform
import re
import shutil
import socket
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ARCH = {"aarch64": "arm64", "arm64": "arm64", "x86_64": "amd64", "amd64": "amd64"}
LABEL = "useless.setup.revision"
MOUNTS = {"home": "/var/lib/useless", "trusted": "/usr/lib/useless/trusted"}


class SetupError(Exception):
    """Only pass fixed, safe-to-print error codes to this exception."""


def run(*args, timeout=20, stdin=subprocess.DEVNULL):
    try:
        result = subprocess.run(args, cwd=ROOT, stdin=stdin, stdout=subprocess.PIPE,
                                stderr=subprocess.DEVNULL, timeout=timeout, check=True)
    except (OSError, subprocess.SubprocessError) as exc:
        if args[:2] == ("docker", "build"):
            raise SetupError("build_failed") from exc
        raise SetupError("docker_failed" if args[0] == "docker" else "git_failed") from exc
    return result.stdout.decode().strip()


def revision():
    return run("git", "rev-parse", "--verify", "HEAD")


def local_engine():
    host = os.environ.get("DOCKER_HOST") or run(
        "docker", "context", "inspect", "--format", '{{(index .Endpoints "docker").Host}}')
    if not host.startswith("unix://") or (os.getenv("DOCKER_HOST") and os.getenv("DOCKER_CONTEXT")):
        raise SetupError("local_docker_required")
    arch = run("docker", "version", "--format", "{{.Server.Os}}/{{.Server.Arch}}")
    if arch not in {"linux/arm64", "linux/amd64"}:
        raise SetupError("unsupported_engine")
    return arch


def plan():
    result = {"host": platform.system(), "architecture": ARCH.get(platform.machine(), "unknown"),
              "python": platform.python_version(),
              "installed_cli": bool(shutil.which("useless")), "revision": None, "docker": "missing"}
    try:
        result["revision"] = revision()
    except SetupError:
        pass
    if shutil.which("docker"):
        try:
            result["docker"] = local_engine()
        except SetupError as exc:
            result["docker"] = str(exc)
    return result


def build(commit, arch):
    # Transfer only committed image inputs. Never upload the working directory or credentials.
    with tempfile.TemporaryDirectory() as tmp:
        archive = Path(tmp) / "source.tar"
        iid = Path(tmp) / "image-id"
        run("git", "archive", "--format=tar", "--output", str(archive), commit, "--",
            "Cargo.toml", "Cargo.lock", "src", "web", "image", "trusted", "profiles")
        with archive.open("rb") as source:
            run("docker", "build", "--iidfile", str(iid), "--platform", arch,
                "--build-arg", f"USELESS_REVISION={commit}", "-f", "image/Dockerfile.core",
                "-", timeout=3600, stdin=source)
        image = iid.read_text().strip()
    if not re.fullmatch(r"sha256:[0-9a-f]{64}", image):
        raise SetupError("bad_image_id")
    return image


def inspect(kind, name):
    return json.loads(run("docker", kind, "inspect", "--format", "{{json .}}", name))


def check_image(image, commit, arch):
    info = inspect("image", image)
    labels = info["Config"]["Labels"] or {}
    if (info["Id"] != image or f'{info["Os"]}/{info["Architecture"]}' != arch
            or labels.get("org.opencontainers.image.revision") != commit
            or labels.get("useless.profile") != "development" or labels.get("useless.model") != "none"):
        raise SetupError("image_mismatch")


def check_port(port):
    # Check before the build and again before allocating persistent resources.
    try:
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", port))
    except OSError as exc:
        raise SetupError("port_unavailable") from exc


def provision(profile, port, commit):
    if not 1024 <= port <= 65535 or not re.fullmatch("[0-9a-f]{40}", commit) or commit != revision():
        raise SetupError("check_port_and_revision")
    arch = local_engine()
    name = f"useless-{profile}"
    volumes = {f"{name}-{suffix}": dest for suffix, dest in MOUNTS.items()}
    containers = run("docker", "container", "ls", "-a", "--format", "{{.Names}}").splitlines()
    existing = set(run("docker", "volume", "ls", "-q").splitlines())
    if name not in containers:
        if existing.intersection(volumes):
            raise SetupError("existing_volumes")
        check_port(port)
        image = build(commit, arch)
        check_image(image, commit, arch)
        check_port(port)
        args = ["docker", "run", "-d", "--name", name, "--label", f"{LABEL}={commit}",
                "-p", f"127.0.0.1:{port}:8787"]
        for volume, dest in volumes.items():
            run("docker", "volume", "create", "--label", f"{LABEL}={commit}", volume)
            if (inspect("volume", volume)["Labels"] or {}).get(LABEL) != commit:
                raise SetupError("volume_mismatch")
            args.extend(["--mount", f"type=volume,src={volume},dst={dest}"])
        run(*args, image, "web")
    container = inspect("container", name)
    ports = {"8787/tcp": [{"HostIp": "127.0.0.1", "HostPort": str(port)}]}
    mounts = {m["Name"]: m["Destination"] for m in container["Mounts"]
              if m["Type"] == "volume" and m["RW"]}
    if ((container["Config"]["Labels"] or {}).get(LABEL) != commit
            or container["HostConfig"]["PortBindings"] != ports or container["HostConfig"]["Privileged"]
            or mounts != volumes or len(container["Mounts"]) != 2):
        raise SetupError("container_mismatch")
    check_image(container["Image"], commit, arch)
    for volume in volumes:
        if (inspect("volume", volume)["Labels"] or {}).get(LABEL) != commit:
            raise SetupError("volume_mismatch")
    if not container["State"]["Running"]:
        raise SetupError("container_stopped")
    return {"container": name, "volumes": list(volumes), "image": container["Image"],
            "storage": "mounted", "url": f"http://127.0.0.1:{port}", "status": "running"}
