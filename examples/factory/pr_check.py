"""Normalize one operator-approved same-repository pull request. No network."""
import hashlib
import json
import os
import re
import subprocess
import tempfile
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
        if path.is_symlink() or path.read_text() != encoded:
            raise Rejected("journal")
        return False
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(fd, "w") as handle:
        handle.write(encoded)
        handle.flush()
        os.fsync(handle.fileno())
    return True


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


def request_for(binding, spec):
    """Return the stable job name and RequestRef for one bound check."""
    name = job_name(binding)
    request = {"verification": spec.get("id"), "version": spec.get("version"), "isolation": "container"}
    if not all(isinstance(v, str) and ALIAS.fullmatch(v) for v in request.values()):
        raise Rejected("request")
    if spec.get("base", {}).get("revision") != binding.get("base") or spec.get("head", {}).get("revision") != binding.get("head"):
        raise Rejected("binding")
    return name, request


def queue(device, home, binding, spec, pinned_key):
    """Submit one RequestRef, reconcile a lost reply, and accept only a current receipt."""
    if not isinstance(binding, dict) or not isinstance(spec, dict):
        raise Rejected("request")
    _tools(device)
    name, request = request_for(binding, spec)
    record = {"name": name, "binding": binding, "request": request}
    fresh = _write_journal(home, record)
    text = json.dumps(request, separators=(",", ":"), sort_keys=True)
    if fresh:
        try:
            report = device.call("factory.submit", target=name, text=text)
        except Exception:
            fresh = False
    if not fresh:
        try:
            report = device.call("factory.status", target=name, text=text)
        except Exception:
            raise Rejected("uncertain") from None
        if not isinstance(report, dict) or report.get("request_matches") is not True:
            raise Rejected("mismatch")
    if not isinstance(report, dict) or report.get("name") != name:
        raise Rejected("target")
    if report.get("status") != "completed" or report.get("verified") is not True or report.get("cleanup") != "clear":
        raise Rejected("incomplete")
    packet = _read_receipt(home, name)
    view = _verify_receipt(name, request["version"], binding["base"], binding["head"], pinned_key, packet)
    return {"name": name, "verified": True, "cleanup": view["cleanup"], "request": request}


def accept(device, binding, version):
    """Accept a finished check with the device's pinned readback without operator files."""
    try:
        from . import submit
    except ImportError:
        import submit
    name = job_name(binding)
    try:
        view = submit.verification_receipt(device, name, version, binding["base"], binding["head"])
    except (RuntimeError, ValueError):
        raise Rejected("receipt") from None
    if view["outcome"] != "pass":
        raise Rejected(view["outcome"])
    return {"name": name, "verified": True, "cleanup": view["cleanup"]}


PUBLIC_CHECK = ("external_id", "head", "status", "conclusion")


def external_id(app_id, binding):
    return "check-%s-%s-%s-%s-%s" % (
        app_id, binding["repo_id"], binding["number"], binding["base"], binding["head"]
    )


def _conclusion(decision):
    if not isinstance(decision, dict) or decision.get("authenticated") is not True:
        raise Rejected("decision")
    verdict = decision.get("verdict")
    cleanup = decision.get("cleanup")
    if verdict == "pending":
        return "pending", None
    if verdict == "pass" and cleanup == "clear" and decision.get("verified") is True:
        return "completed", "success"
    if verdict == "fail":
        return "completed", "failure"
    if verdict == "inconclusive":
        return "completed", "inconclusive"
    raise Rejected("decision")


def publish_check(transport, approved, installation, app, binding, decision, reread, home):
    """Publish one advisory check. A lost create is reconciled by external identity."""
    if not isinstance(app, dict) or app.get("id") != approved.get("app_id"):
        raise Rejected("app")
    if installation != approved.get("installation_id"):
        raise Rejected("installation")
    fresh = normalize(approved, installation, reread())
    if fresh != binding:
        raise Rejected("changed")
    status, conclusion = _conclusion(decision)
    identity = external_id(app["id"], binding)
    found = transport.lookup(identity)
    if not isinstance(found, list):
        raise Rejected("lookup")
    if len(found) > 1:
        raise Rejected("ambiguous")
    body = {"external_id": identity, "head": binding["head"], "status": status, "conclusion": conclusion}
    pending = {**body, "status": "pending", "conclusion": None}
    def project(value):
        if not isinstance(value, dict) or not set(PUBLIC_CHECK) <= value.keys():
            raise Rejected("receipt")
        return {key: value[key] for key in PUBLIC_CHECK}

    saved = project(found[0]) if found else None
    if not saved or (saved == pending and status == "completed"):
        if saved and not hasattr(transport, "complete"):
            raise Rejected("pending")
        try:
            saved = transport.complete(body) if saved else transport.create(body)
        except Exception:
            found = transport.lookup(identity)
            if not isinstance(found, list) or len(found) != 1:
                raise Rejected("uncertain") from None
            saved = found[0]
    public = project(saved)
    if public != body:
        raise Rejected("receipt")
    path = Path(home) / "factory" / "verification" / "checks" / (identity + ".json")
    path.parent.mkdir(parents=True, exist_ok=True)
    os.chmod(path.parent, 0o700)
    encoded = json.dumps(public, sort_keys=True, separators=(",", ":"))
    if path.is_symlink():
        raise Rejected("receipt")
    if path.exists():
        old = path.read_text()
        if old == encoded:
            return public
        if status != "completed" or old != json.dumps(pending, sort_keys=True, separators=(",", ":")):
            raise Rejected("receipt")
        with tempfile.NamedTemporaryFile("w", dir=path.parent, delete=False) as draft:
            draft.write(encoded)
        os.replace(draft.name, path)
    else:
        fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(fd, "w") as handle:
            handle.write(encoded)
    return public


API_HOST = "api.github.invalid"
API_DEADLINE = 15
PR_FIELDS = ("number", "state", "base", "head")


class HttpAdapter:
    """Pinned GitHub reader and check reporter. The credential stays in a private file."""

    def __init__(self, client, config, credential):
        if not isinstance(config, dict) or config.get("host") != API_HOST:
            raise Rejected("host")
        if config.get("reporting") not in (None, False, True):
            raise Rejected("config")
        self.client = client
        self.config = config
        self.credential = Path(credential)
        self.calls = []

    def _token(self):
        path = self.credential
        if not path.is_file() or path.is_symlink() or path.stat().st_mode & 0o077:
            raise Rejected("credential")
        token = path.read_text().strip()
        if not token or any(ch.isspace() for ch in token):
            raise Rejected("credential")
        return token

    def request(self, method, path, body=None):
        allowed = (
            method == "GET" and path == "/repos/%s/pulls/%s" % (self.config["repo_id"], self.config["number"])
        ) or (
            method == "GET" and path == "/repos/%s/commits/%s/check-runs" % (self.config["repo_id"], self.config["head"])
        ) or (
            method == "POST" and path == "/repos/%s/check-runs" % self.config["repo_id"] and self.config.get("reporting") is True
        )
        if not allowed or "?" in path:
            raise Rejected("operation")
        token = self._token()
        self.calls.append({"method": method, "path": path, "host": API_HOST, "deadline": API_DEADLINE})
        response = self.client.request(method, API_HOST, path, body=body, deadline=API_DEADLINE, authorization=token)
        if not isinstance(response, dict):
            raise Rejected("response")
        if response.get("redirect"):
            raise Rejected("redirect")
        status = response.get("status")
        if status == 401:
            raise Rejected("credential")
        if status == 429:
            raise Rejected("rate")
        if status != 200 and not (method == "POST" and status == 201):
            raise Rejected("response")
        payload = response.get("body")
        if method == "GET" and path.endswith("/check-runs"):
            if not isinstance(payload, dict) or not isinstance(payload.get("check_runs"), list):
                raise Rejected("ambiguous")
            if len(payload["check_runs"]) > 1:
                raise Rejected("ambiguous")
            return payload
        if method == "GET":
            if not isinstance(payload, dict) or any(key not in payload for key in PR_FIELDS):
                raise Rejected("response")
            return {key: payload[key] for key in PR_FIELDS}
        return payload


class RecordingChecks:
    def __init__(self):
        self.saved = {}
        self.created = []

    def lookup(self, identity):
        item = self.saved.get(identity)
        return [] if item is None else [item]

    def create(self, body):
        self.created.append(dict(body))
        self.saved[body["external_id"]] = dict(body)
        return dict(body)

    def complete(self, body):
        key = body["external_id"]
        if self.saved[key]["status"] != "pending" or body["status"] != "completed":
            raise Rejected("transition")
        self.saved[key] = dict(body)
        return dict(body)


def _pull(base, head):
    repo = {
        "id": 101, "name": "refunds", "full_name": "acme/refunds",
        "private": True, "owner": {"login": "acme"},
    }
    return {
        "number": 7, "state": "open",
        "base": {"ref": "main", "sha": base, "repo": repo},
        "head": {"sha": head, "repo": repo},
    }


def rehearse(home):
    """Replay a failed revision, a restart, a stale base and one repair. No network."""
    root = Path(home)
    root.mkdir(parents=True, exist_ok=True)
    journal = root / "rehearsal.json"
    approved = {
        "repo_id": 101, "owner": "acme", "name": "refunds",
        "installation_id": 55, "base_ref": "main", "app_id": 9,
    }
    transport = RecordingChecks()
    failed_pull = _pull("a" * 40, "b" * 40)
    failed = normalize(approved, 55, failed_pull)
    identity = external_id(9, failed)
    receipt = root / "factory/verification/checks" / (identity + ".json")
    if receipt.exists():
        transport.saved[identity] = json.loads(receipt.read_text())
    else:
        publish_check(
            transport, approved, 55, {"id": 9}, failed,
            {"authenticated": True, "verified": False, "verdict": "pending", "cleanup": "unknown"},
            lambda: failed_pull, root,
        )
    # Reload from the durable receipt just as a second process would.
    transport = RecordingChecks()
    previous = json.loads(receipt.read_text())
    transport.saved[identity] = previous
    red = publish_check(
        transport, approved, 55, {"id": 9}, failed,
        {"authenticated": True, "verified": False, "verdict": "fail", "cleanup": "clear"},
        lambda: failed_pull, root,
    )
    restarted = json.loads(journal.read_text()) if journal.exists() else {}
    stale_rejected = False
    try:
        publish_check(
            transport, approved, 55, {"id": 9}, failed,
            {"authenticated": True, "verified": True, "verdict": "pass", "cleanup": "clear"},
            lambda: _pull("d" * 40, "b" * 40), root,
        )
    except Rejected:
        stale_rejected = True
    repaired_pull = _pull("a" * 40, "c" * 40)
    repaired = normalize(approved, 55, repaired_pull)
    passed = publish_check(
        RecordingChecks(), approved, 55, {"id": 9}, repaired,
        {"authenticated": True, "verified": True, "verdict": "pass", "cleanup": "clear"},
        lambda: repaired_pull, root / "passed",
    )
    state = {
        "failed": {"head": failed["head"], "verdict": "fail", "id": red["external_id"]},
        "passed": {"head": repaired["head"], "verdict": "pass", "id": passed["external_id"]},
        "interventions": 2,
        "restart_reused": previous["external_id"] == red["external_id"] and not transport.created,
        "stale_base_rejected": stale_rejected,
        "delayed": previous["status"] == "pending" or restarted.get("delayed") is True,
        "calls": 0,
    }
    journal.write_text(json.dumps(state, sort_keys=True))
    return state


REVIEW_POLICY = {"repo_id", "verifier_key", "version", "required_ci", "classes", "sensitive",
                 "reviewers", "required_reviews", "max_age"}
REVIEW_EVIDENCE = {"base", "head", "author", "files", "receipt", "verified_at", "ci", "reviews",
                   "override", "uncertain"}


def _stamp(value, now, max_age):
    if type(value) is not int or value > now:
        raise Rejected("uncertain_evidence")
    if now - value > max_age:
        raise Rejected("expired_evidence")


def _review_policy(approved, policy):
    try:
        valid = (isinstance(policy, dict) and set(policy) == REVIEW_POLICY
                 and policy["repo_id"] == approved["repo_id"]
                 and _digest(policy["verifier_key"]) and isinstance(policy["version"], str)
                 and isinstance(policy["classes"], dict) and policy["classes"]
                 and all(isinstance(k, str) and k.endswith("/") and isinstance(v, list)
                         and all(isinstance(r, str) for r in v) for k, v in policy["classes"].items())
                 and all(isinstance(policy[k], list) and all(isinstance(v, str) and v for v in policy[k])
                         for k in ("required_ci", "sensitive", "reviewers"))
                 and policy["required_ci"] and policy["reviewers"]
                 and _positive(policy["required_reviews"]) and _positive(policy["max_age"]))
    except (KeyError, TypeError, ValueError):
        valid = False
    if not valid:
        raise Rejected("risk_policy_required")


def _review_reasons(approved, installation, binding, policy, evidence, reread, now, verifier=None):
    _review_policy(approved, policy)
    try:
        fresh = normalize(approved, installation, reread())
    except Exception:
        raise Rejected("pull_unavailable") from None
    if fresh != binding or evidence["base"] != binding["base"] or evidence["head"] != binding["head"]:
        raise Rejected("stale_revision")
    if evidence["override"] is not False:
        raise Rejected("override_present")
    if evidence["uncertain"] is not False:
        raise Rejected("uncertain_evidence")
    age = policy["max_age"]
    files = evidence["files"]
    if not isinstance(files, list) or not files:
        raise Rejected("unclassified_change")
    needed = set()
    for name in files:
        parts = name.split("/") if isinstance(name, str) else [""]
        if any(part in ("", ".", "..") for part in parts) or "\\" in name:
            raise Rejected("unclassified_change")
        if name.startswith(".github/") or any(name.startswith(prefix) for prefix in policy["sensitive"]):
            raise Rejected("sensitive_path")
        matches = [roles for prefix, roles in policy["classes"].items() if name.startswith(prefix)]
        if not matches:
            raise Rejected("unclassified_change")
        for roles in matches:
            needed.update(roles)
    name = job_name(binding)
    receipt = evidence["receipt"]
    if not isinstance(receipt, bytes):
        raise Rejected("verdict_required")
    _stamp(evidence["verified_at"], now, age)
    try:
        view = (verifier or _verify_receipt)(name, policy["version"], binding["base"], binding["head"],
                                             policy["verifier_key"], receipt)
        signed = json.loads(json.loads(receipt)["payload"])
    except Exception:
        raise Rejected("verdict_required") from None
    if view.get("signature_verified") is not True or signed["repo_id"] != binding["repo_id"] \
            or signed["change"] != binding["number"]:
        raise Rejected("verdict_required")
    ci = evidence["ci"]
    for check in policy["required_ci"]:
        runs = [run for run in ci if run.get("name") == check]
        if not runs:
            raise Rejected("ci_missing")
        for run in runs:
            if run.get("head") != binding["head"]:
                raise Rejected("stale_revision")
            if run.get("conclusion") != "success":
                raise Rejected("ci_failed")
            _stamp(run.get("at"), now, age)
    author = evidence["author"]
    if not isinstance(author, str) or not author:
        raise Rejected("uncertain_evidence")
    latest = {}
    for review in sorted(evidence["reviews"], key=lambda r: r["at"]):
        who = review["reviewer"]
        if who in policy["reviewers"] and who != author:
            latest[who] = review
    if any(r.get("state") == "changes_requested" for r in latest.values()):
        raise Rejected("changes_requested")
    approvals = [r for r in latest.values() if r.get("state") == "approved"]
    current = []
    for review in approvals:
        if review.get("head") == binding["head"] and review.get("base") == binding["base"]:
            _stamp(review.get("at"), now, age)
            current.append(review)
    if len(current) < policy["required_reviews"] or not needed <= {r["reviewer"] for r in current}:
        raise Rejected("stale_review" if len(current) < len(approvals) else "review_missing")
    try:
        again = normalize(approved, installation, reread())
    except Exception:
        raise Rejected("pull_unavailable") from None
    if again != binding:
        raise Rejected("stale_revision")


def review_eligibility(approved, installation, binding, policy, evidence, reread, now, verifier=None):
    """Read-only advisory decision. It grants no merge authority."""
    try:
        if not isinstance(evidence, dict) or set(evidence) != REVIEW_EVIDENCE or type(now) is not int:
            raise Rejected("uncertain_evidence")
        _review_reasons(approved, installation, binding, policy, evidence, reread, now, verifier)
    except Rejected as error:
        return {"decision": "not_ready", "reason": str(error), "merge_authority": False, "writes": 0}
    except Exception:
        return {"decision": "not_ready", "reason": "uncertain_evidence", "merge_authority": False, "writes": 0}
    return {"decision": "ready_for_review", "reason": None, "base": binding["base"], "head": binding["head"],
            "merge_authority": False, "writes": 0}


def dry_run(config):
    if not isinstance(config, dict) or config.get("host") != API_HOST:
        raise Rejected("host")
    return {
        "mode": "dry-run",
        "host": API_HOST,
        "reporting": False,
        "calls": 0,
        "repo_id": config.get("repo_id"),
        "number": config.get("number"),
    }


def main(argv=None):
    import argparse
    parser = argparse.ArgumentParser(description="Plan a private pull request check.")
    parser.add_argument("--config", required=True)
    parser.add_argument("--report", action="store_true")
    parser.add_argument("--credential")
    parser.add_argument("--verifier-key")
    args = parser.parse_args(argv)
    config = json.loads(Path(args.config).read_text())
    if not args.report:
        print(json.dumps(dry_run(config), sort_keys=True))
        return 0
    raise SystemExit("reporting stays disabled: only an offline recording transport is available")


if __name__ == "__main__":
    raise SystemExit(main())

