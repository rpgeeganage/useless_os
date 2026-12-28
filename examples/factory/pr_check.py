"""Normalize one operator-approved same-repository pull request. No network."""
import hashlib
import json
import os
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

SHA = re.compile(r"^[0-9a-f]{40}$")
DIGEST = re.compile(r"^[0-9a-f]{64}$")
NAME = re.compile(r"^[A-Za-z0-9_.-]+$")
ALIAS = re.compile(r"^[a-z0-9](?:[a-z0-9-]{0,46}[a-z0-9])?$")
MAX_ARCHIVE = 24 * 1024 * 1024
PINNED_HOST = "codeload.github.invalid"


class Rejected(ValueError):
    effects = 0


def _positive(value):
    if isinstance(value, bool) or not isinstance(value, int) or value < 1:
        raise Rejected("identity")
    return value


def _sha(value):
    if not isinstance(value, str) or not SHA.fullmatch(value):
        raise Rejected("revision")
    return value


def _name(value):
    if not isinstance(value, str) or not NAME.fullmatch(value):
        raise Rejected("repository")
    return value


def _repo(value, approved):
    if not isinstance(value, dict):
        raise Rejected("repository")
    repo_id = _positive(value.get("id"))
    name = _name(value.get("name"))
    owner = value.get("owner")
    login = owner.get("login") if isinstance(owner, dict) else None
    full_name = value.get("full_name")
    if repo_id != approved["repo_id"] or name != approved["name"] or login != approved["owner"]:
        raise Rejected("repository")
    if full_name != approved["owner"] + "/" + approved["name"]:
        raise Rejected("repository")
    if value.get("private") is not True:
        raise Rejected("repository")
    return repo_id


def normalize(approved, installation, pull, event=None):
    """Return a stable binding. Event payloads are wakeups and grant no authority."""
    del event
    if not isinstance(approved, dict) or not isinstance(pull, dict):
        raise Rejected("request")
    repo_id = _positive(approved.get("repo_id"))
    owner = _name(approved.get("owner"))
    name = _name(approved.get("name"))
    installation_id = _positive(approved.get("installation_id"))
    base_ref = approved.get("base_ref")
    if not isinstance(base_ref, str) or not base_ref or base_ref != base_ref.strip() or "/" in base_ref:
        raise Rejected("base")
    if _positive(installation) != installation_id:
        raise Rejected("installation")
    approved = {"repo_id": repo_id, "owner": owner, "name": name}
    if pull.get("state") != "open":
        raise Rejected("pull")
    number = _positive(pull.get("number"))
    base = pull.get("base")
    head = pull.get("head")
    if not isinstance(base, dict) or not isinstance(head, dict):
        raise Rejected("pull")
    if base.get("ref") != base_ref:
        raise Rejected("base")
    _repo(base.get("repo"), approved)
    if head.get("repo") is None:
        raise Rejected("repository")
    _repo(head.get("repo"), approved)
    return {
        "repo_id": repo_id,
        "installation_id": installation_id,
        "number": number,
        "base_ref": base_ref,
        "base": _sha(base.get("sha")),
        "head": _sha(head.get("sha")),
    }


def _alias(value):
    if not isinstance(value, str) or not ALIAS.fullmatch(value):
        raise Rejected("alias")
    return value


def _digest(value):
    if not isinstance(value, str) or not DIGEST.fullmatch(value):
        raise Rejected("digest")
    return value


def _confined(home, alias, revision):
    root = Path(home).resolve()
    dest = (root / "factory" / "sources" / alias / (revision + ".tar.gz")).resolve()
    if root not in dest.parents:
        raise Rejected("path")
    return dest


def _stream(transport, repo_id, revision, token):
    try:
        response = transport.fetch(repo_id, revision, host=PINNED_HOST, authorization=token)
    except Exception:
        raise Rejected("transport") from None
    if not isinstance(response, dict):
        raise Rejected("transport")
    if response.get("redirect"):
        raise Rejected("redirect")
    chunks = response.get("body")
    if chunks is None:
        raise Rejected("transport")
    hasher = hashlib.sha256()
    data = bytearray()
    for chunk in chunks:
        if not isinstance(chunk, (bytes, bytearray)):
            raise Rejected("transport")
        data.extend(chunk)
        if len(data) > MAX_ARCHIVE:
            raise Rejected("size")
        hasher.update(chunk)
    if not data:
        raise Rejected("size")
    return bytes(data), hasher.hexdigest()


def _write_exclusive(dest, payload):
    dest.parent.mkdir(parents=True, exist_ok=True)
    os.chmod(dest.parent, 0o700)
    if dest.exists():
        current = dest.read_bytes()
        if current != payload:
            raise Rejected("exists")
        if dest.stat().st_mode & 0o077:
            raise Rejected("exists")
        return
    tmp = dest.with_name(dest.name + ".part")
    flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL
    fd = os.open(tmp, flags, 0o600)
    try:
        with os.fdopen(fd, "wb") as handle:
            handle.write(payload)
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(tmp, dest)
        os.chmod(dest, 0o600)
    except Exception:
        if tmp.exists():
            tmp.unlink()
        raise


def stage(home, approved, installation, pull, template, transport, reread, token=None):
    """Fetch exact commits, stage private archives and bind from the operator template."""
    if not isinstance(template, dict) or not callable(reread):
        raise Rejected("template")
    binding = normalize(approved, installation, pull)
    alias = _alias(template.get("repo"))
    if template.get("repo_id") != binding["repo_id"] or template.get("change") != binding["number"]:
        raise Rejected("template")
    if template.get("suite") is None or template.get("cases") is None:
        raise Rejected("template")
    created = []
    pins = {}
    try:
        for side in ("base", "head"):
            revision = binding[side]
            payload, digest = _stream(transport, binding["repo_id"], revision, token)
            expected = None
            pin = template.get(side)
            if isinstance(pin, dict) and pin.get("archive_sha256"):
                expected = _digest(pin.get("archive_sha256"))
            if expected and expected != digest:
                raise Rejected("digest")
            pins[side] = {"repo": alias, "revision": revision, "archive_sha256": digest, "bytes": payload}
        fresh = normalize(approved, installation, reread())
        if fresh != binding:
            raise Rejected("changed")
        for side in ("base", "head"):
            dest = _confined(home, alias, pins[side]["revision"])
            existed = dest.exists()
            _write_exclusive(dest, pins[side]["bytes"])
            if not existed:
                created.append(dest)
        spec = {key: template[key] for key in template if key not in ("base", "head", "dest", "path")}
        spec["repo_id"] = binding["repo_id"]
        spec["change"] = binding["number"]
        spec["base"] = {key: pins["base"][key] for key in ("repo", "revision", "archive_sha256")}
        spec["head"] = {key: pins["head"][key] for key in ("repo", "revision", "archive_sha256")}
        return spec
    except Exception as exc:
        for dest in created:
            if dest.exists():
                dest.unlink()
        if isinstance(exc, Rejected):
            raise
        raise Rejected("stage") from None


def job_name(binding):
    name = "pr-%s-%s-%s-%s" % (
        binding["repo_id"], binding["number"], binding["base"][:8], binding["head"][:8]
    )
    if len(name) > 64 or "--" in name or name.startswith("-") or name.endswith("-"):
        raise Rejected("name")
    if not re.fullmatch(r"[a-z0-9]+(?:-[a-z0-9]+)*", name):
        raise Rejected("name")
    return name


def _tools(device):
    try:
        listed = device.request("/a2c/tools")["tools"]
        runtime = device.call("sandbox.status")
    except Exception:
        raise Rejected("preflight") from None
    names = {item.get("name") for item in listed if isinstance(item, dict)}
    if {"factory.submit", "factory.status"} - names:
        raise Rejected("preflight")
    if not isinstance(runtime, dict) or runtime.get("status") != "connected" or runtime.get("jobs_eligible") is not True:
        raise Rejected("preflight")


def _journal_path(home, name):
    return Path(home) / "factory" / "verification" / "journal" / (name + ".json")


def _write_journal(home, record):
    path = _journal_path(home, record["name"])
    path.parent.mkdir(parents=True, exist_ok=True)
    os.chmod(path.parent, 0o700)
    encoded = json.dumps(record, sort_keys=True, separators=(",", ":"))
    if path.exists():
        if path.read_text() != encoded:
            raise Rejected("journal")
        return
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(fd, "w") as handle:
        handle.write(encoded)


def _read_receipt(home, name):
    path = Path(home) / "factory" / "verification" / "receipts" / (name + ".json")
    if not path.is_file() or path.is_symlink():
        raise Rejected("receipt")
    if path.stat().st_mode & 0o077:
        raise Rejected("receipt")
    return path.read_bytes()


def _verify_receipt(name, version, base, head, pinned, packet):
    binary = ROOT / "target" / "debug" / "examples" / "verify_check"
    if not binary.is_file():
        raise Rejected("verifier")
    proc = subprocess.run(
        [str(binary), name, version, base, head, pinned],
        input=packet,
        capture_output=True,
        cwd=ROOT,
    )
    if proc.returncode != 0:
        raise Rejected("receipt")
    try:
        view = json.loads(proc.stdout.decode())
    except json.JSONDecodeError:
        raise Rejected("receipt") from None
    if view.get("job") != name or view.get("base") != base or view.get("head") != head:
        raise Rejected("receipt")
    if view.get("verdict") != "pass" or view.get("cleanup") != "clear":
        raise Rejected("receipt")
    return view


def queue(device, home, binding, spec, pinned_key):
    """Submit one RequestRef, reconcile a lost reply, and accept only a current receipt."""
    if not isinstance(binding, dict) or not isinstance(spec, dict):
        raise Rejected("request")
    _tools(device)
    name = job_name(binding)
    request = {"verification": spec.get("id"), "version": spec.get("version"), "isolation": "container"}
    if request["verification"] != spec.get("id") or not request["version"]:
        raise Rejected("request")
    if spec.get("base", {}).get("revision") != binding.get("base") or spec.get("head", {}).get("revision") != binding.get("head"):
        raise Rejected("binding")
    record = {"name": name, "binding": binding, "request": request}
    _write_journal(home, record)
    text = json.dumps(request, separators=(",", ":"), sort_keys=True)
    try:
        report = device.call("factory.submit", target=name, text=text)
    except Exception:
        try:
            report = device.call("factory.status", target=name, text=text)
        except Exception:
            raise Rejected("uncertain") from None
        if not isinstance(report, dict) or report.get("request_matches") is not True:
            raise Rejected("mismatch")
    if not isinstance(report, dict) or report.get("name", name) != name:
        raise Rejected("target")
    packet = _read_receipt(home, name)
    view = _verify_receipt(name, request["version"], binding["base"], binding["head"], pinned_key, packet)
    return {"name": name, "verified": True, "cleanup": view["cleanup"], "request": request}

