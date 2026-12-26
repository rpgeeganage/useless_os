#!/usr/bin/env python3
"""External agent setup. Run from a trusted checkout on Linux or macOS."""

import argparse
import fcntl
import hashlib
import http.client
import json
import os
from pathlib import Path
import re
import secrets
import ssl
import stat
import sys
import tempfile
import time
from urllib.parse import urlencode, urlsplit

if __package__:
    from .agent_docker import SetupError, plan, provision
else:
    from agent_docker import SetupError, plan, provision

MAX_BYTES = 4 * 1024 * 1024
HEX = r"[0-9a-f]{64}"
NAME = r"[a-z0-9][a-z0-9_-]{0,63}"


def origin(url):
    if not url or not url.isascii() or re.search(r"[\s\\?#@%]", url):
        raise SetupError("invalid_origin")
    try:
        parts = urlsplit(url)
        host = parts.hostname
        port = parts.port
    except ValueError as exc:
        raise SetupError("invalid_origin") from exc
    if (not host or parts.path not in {"", "/"} or port == 0
            or parts.netloc.endswith(":") or parts.scheme not in {"http", "https"}):
        raise SetupError("invalid_origin")
    if parts.scheme == "http" and host not in {"127.0.0.1", "::1", "localhost"}:
        raise SetupError("tls_required")
    return f"{parts.scheme}://{parts.netloc.lower()}"


class HttpError(SetupError):
    def __init__(self, status):
        self.status = status
        super().__init__(f"http_{status}")


def request(url, path, token=None, body=None):
    # Always construct a new connection to the caller-supplied origin. Ignore
    # discovery URLs, redirects, proxy environment variables and cookies.
    parts = urlsplit(url)
    cls = http.client.HTTPSConnection if parts.scheme == "https" else http.client.HTTPConnection
    conn = cls(parts.hostname, parts.port, timeout=15)
    headers = {"Accept": "application/json", "Content-Type": "application/json"}
    if token:
        if not re.fullmatch(r"[A-Za-z0-9_-]{1,256}", token):
            raise SetupError("wrong_credential")
        headers["Authorization"] = "Bearer " + token
    try:
        data = json.dumps(body).encode() if body is not None else None
        conn.request("POST" if data else "GET", path, data, headers)
        response = conn.getresponse()
        if response.status != 200:
            raise HttpError(response.status)
        raw = response.read(MAX_BYTES + 1)
        if len(raw) > MAX_BYTES:
            raise SetupError("response_too_large")
        result = json.loads(raw)
        if not isinstance(result, dict) or (token and token in json.dumps(result)):
            raise SetupError("unsafe_response")
        return result
    except ssl.SSLError as exc:
        raise SetupError("tls_failed") from exc
    except (OSError, http.client.HTTPException) as exc:
        raise SetupError("connection_failed") from exc
    finally:
        conn.close()


def discover(url):
    card = request(url, "/.well-known/agent-card.json")
    info = card.get("useless")
    if card.get("name") != "Useless OS" or not isinstance(info, dict) or not info.get("mode"):
        raise SetupError("invalid_card")
    pairing = info.get("pairing")
    if pairing is not None and (not isinstance(pairing, dict) or pairing.get("version") != 1
            or pairing.get("approval") != "local" or not re.fullmatch(HEX, pairing.get("device_id", ""))):
        raise SetupError("unsupported_pairing")
    return info


def private(path, is_dir=False):
    entry = path.lstat()
    kind = stat.S_ISDIR if is_dir else stat.S_ISREG
    if (not kind(entry.st_mode) or entry.st_uid != os.getuid() or entry.st_mode & 0o077
            or (not is_dir and entry.st_nlink != 1)):
        raise SetupError("unsafe_profile")


def save(path, state):
    temp = tempfile.NamedTemporaryFile(dir=path.parent, mode="w", delete=False)
    try:
        with temp:
            json.dump(state, temp)
            temp.flush()
            os.fsync(temp.fileno())
        os.replace(temp.name, path)
    finally:
        Path(temp.name).unlink(missing_ok=True)


def fingerprint(token):
    return hashlib.sha256(token.encode("ascii")).hexdigest()


def approval(args, path, state, pairing):
    if args.evaluation and "reader" not in state:
        state["reader"] = "uev_" + secrets.token_hex(32)
        state.pop("deadline", None)
    now = int(time.time())
    if not now < state.get("deadline", 0) <= now + 900:
        state["deadline"] = now + 600
        save(path, state)
    command = (f"pair approve {args.profile} --device {state['device']} "
               f"--expires-at {int(state['deadline'])} --caller-sha256 {fingerprint(state['caller'])}")
    if args.evaluation:
        command += " --eval-self-export-sha256 " + fingerprint(state["reader"])
    return {"status": "needs_approval", "ready_for_work": False,
            "auth_enabled": pairing.get("auth_enabled") is True,
            "evaluation_requested": args.evaluation, "operator_args": command}


def action(url, token, name, **args):
    session = secrets.token_hex(16)
    call = secrets.token_hex(16)
    result = request(url, "/a2c", token, {"type": "ACTION", "seq": 1, "session_id": session,
                                         "tool_call_id": call, "tool": name, "args": args})
    if (result.get("type") != "TOOL_RESULT" or result.get("status") != "success"
            or result.get("session_id") != session or result.get("tool_call_id") != call
            or not isinstance(result.get("output"), str)):
        raise SetupError("action_failed")
    return result["output"]


def verify(args, url, info, state, catalog):
    if catalog.get("role") != "body" or catalog.get("protocol_version") != "0.2.0":
        raise SetupError("unsupported_a2c")
    names = {item["name"] for item in catalog["tools"]}
    required = {"time.read"} | ({"file.write", "file.read"} if args.probe else set())
    if not required <= names:
        raise SetupError("missing_tools")
    token = state["caller"]
    rpc_id = secrets.token_hex(12)
    reply = request(url, "/a2a", token, {"jsonrpc": "2.0", "id": rpc_id, "method": "ListTasks"})
    if (reply.get("id") != rpc_id or reply.get("jsonrpc") != "2.0" or "error" in reply
            or not isinstance(reply.get("result", {}).get("tasks"), list)):
        raise SetupError("a2a_failed")
    if not action(url, token, "time.read"):
        raise SetupError("action_failed")
    mode = info["mode"]
    inference = "unverified" if info.get("reasoning", {}).get("available") else "unavailable"
    result = {"status": "ready", "ready_for_work": True, "profile": args.profile,
              "authentication": "verified", "storage": "unknown", "workspace": "untested",
              "a2a": "available", "a2c": "available", "verified_actions": 1,
              "evaluation": "enabled" if args.evaluation else "unchecked",
              "inference": "stub" if mode == "stub" else inference}
    if args.probe:
        target = f"uos-check-{secrets.token_hex(16)}.txt"
        proof = secrets.token_hex(32)
        try:
            action(url, token, "file.write", target=target, text=proof)
            if action(url, token, "file.read", target=target) != proof:
                raise SetupError("readback_failed")
            result.update(workspace="readback_verified", verified_actions=3)
            if "file.delete" in names:
                action(url, token, "file.delete", target=target)
                result["verified_actions"] += 1
            else:
                result["retained_probe"] = target
        except SetupError as exc:
            return {"ready_for_work": False, "status": str(exc), "possible_probe": target}
    return result


def connect(args, url, info, state, path):
    pairing = info.get("pairing")
    if not args.from_env:
        if not pairing:
            raise SetupError("existing_credentials_required")
        if not state:
            state.update(url=url, device=pairing["device_id"], profile=args.profile,
                         caller="uac_" + secrets.token_hex(32))
            return approval(args, path, state, pairing)

    def check(pathname, key):
        token = state.get(key)
        if not token or token.startswith("uev_") != (key == "reader"):
            raise SetupError("wrong_credential")
        try:
            return request(url, pathname, token)
        except HttpError as exc:
            if exc.status == 401:
                if args.from_env or state.get(key + "_verified"):
                    raise SetupError(key + "_rejected") from exc
                return None
            raise

    catalog = check("/a2c/tools", "caller")
    if catalog is None:
        return approval(args, path, state, pairing)
    if info.get("auth_required") is not True:
        raise SetupError("authentication_required")
    if not args.from_env and not state.get("caller_verified"):
        state["caller_verified"] = True
        save(path, state)
    if args.evaluation:
        if not args.from_env and "reader" not in state:
            return approval(args, path, state, pairing)
        status = check("/eval/v1/status", "reader")
        if status is None:
            return approval(args, path, state, pairing)
        if status.get("enabled") is not True:
            raise SetupError("evaluation_disabled")
        if set(status["permissions"]) != {"eval.read.self", "eval.export"}:
            raise SetupError("check_evaluation_scope")
        if not args.from_env and not state.get("reader_verified"):
            state["reader_verified"] = True
            save(path, state)
    return verify(args, url, info, state, catalog)


def read_profile(path):
    private(path)
    state = json.loads(path.read_bytes())
    if (not isinstance(state, dict) or not re.fullmatch(HEX, str(state.get("device", "")))
            or not re.fullmatch("uac_" + HEX, str(state.get("caller", "")))
            or ("reader" in state and not re.fullmatch("uev_" + HEX, str(state["reader"])))):
        raise SetupError("invalid_profile_state")
    return state


def check_profile(profile, url, state):
    if state.get("url") != url or state.get("profile") != profile:
        raise SetupError("profile_mismatch")
    info = discover(url)
    if (info.get("pairing") or {}).get("device_id") != state["device"]:
        raise SetupError("device_changed")
    return info


def factory_caller(profile, url=None):
    """Reuse a paired identity without creating a profile or asking for new rights."""
    if not re.fullmatch(NAME, profile):
        raise SetupError("invalid_profile")
    base = Path.home() / ".config" / "useless-os"
    file = base / (profile + ".json")
    if not file.exists():
        raise SetupError("profile_missing")
    private(base, is_dir=True)
    state = read_profile(file)
    if state.get("caller_verified") is not True:
        raise SetupError("credentials_required")
    pinned = origin(url or state.get("url"))
    if check_profile(profile, pinned, state).get("auth_required") is not True:
        raise SetupError("authentication_required")
    return pinned, state["caller"]


def use(args, state, path=None):
    url = origin(args.url or state.get("url"))
    info = check_profile(args.profile, url, state) if state and not args.from_env else discover(url)
    if args.from_env and args.command in {"connect", "a2a", "a2c", "tools"}:
        # A named caller gets 403 on the operator-only status route, even on
        # older devices without pairing metadata.
        if not state.get("caller") or state["caller"].startswith("uev_"):
            raise SetupError("wrong_credential")
        try:
            request(url, "/api/status", state["caller"])
        except HttpError as exc:
            if exc.status != 403:
                raise
        else:
            raise SetupError("named_caller_required")
    if args.command == "connect":
        return connect(args, url, info, state, path)
    key = "caller" if args.command in {"a2a", "a2c", "tools"} else "reader"
    token = state.get(key)
    if not token or (not args.from_env and not state.get(key + "_verified")):
        raise SetupError("credentials_required")
    if token.startswith("uev_") != (key == "reader"):
        raise SetupError("wrong_credential")
    if args.command == "tools":
        return request(url, "/a2c/tools", token)
    if args.command in {"a2a", "a2c"}:
        body = json.load(sys.stdin)
        if not isinstance(body, dict):
            raise SetupError("invalid_message")
        return request(url, "/" + args.command, token, body)
    query = {key: value for key, value in vars(args).items() if key in {"cursor", "since"} and value}
    return request(url, "/eval/v1/" + args.command + ("?" + urlencode(query) if query else ""), token)


def execute(args):
    if args.command == "plan":
        return plan()
    if not re.fullmatch(NAME, args.profile):
        raise SetupError("invalid_profile")
    if args.command == "docker":
        return provision(args.profile, args.port, args.revision)
    if args.from_env:
        return use(args, {"caller": os.getenv("UOS_CALLER_TOKEN"), "reader": os.getenv("UOS_EVAL_TOKEN")})
    base = Path.home() / ".config" / "useless-os"
    base.mkdir(mode=0o700, parents=True, exist_ok=True)
    private(base, is_dir=True)
    path = base / (args.profile + ".json")
    # Hold one lock during first use and approval so two agents cannot mint
    # competing credentials for the same profile.
    fd = os.open(path.with_suffix(".lock"), os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW, 0o600)
    with os.fdopen(fd, "r+") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        state = {}
        if path.exists() or path.is_symlink():
            state = read_profile(path)
        elif args.command != "connect":
            raise SetupError("profile_missing")
        return use(args, state, path)


def cli():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    sub.add_parser("plan", help="inspect host and checkout without provisioning")
    docker = sub.add_parser("docker", help="start a loopback-only Core device")
    docker.add_argument("--profile", required=True)
    docker.add_argument("--revision", required=True, help="reviewed full HEAD commit ID")
    docker.add_argument("--port", type=int, default=8787)
    for name in ("connect", "tools", "a2a", "a2c", "status", "report", "events"):
        cmd = sub.add_parser(name)
        cmd.add_argument("--profile", required=True)
        cmd.add_argument("--url", required=name == "connect")
        cmd.add_argument("--from-env", action="store_true", help="use supplied credentials without saving")
        if name == "connect":
            cmd.add_argument("--evaluation", action="store_true", help="request self read and export")
            cmd.add_argument("--probe", action="store_true", help="verify a new workspace file")
        if name == "report":
            cmd.add_argument("--since")
        if name == "events":
            cmd.add_argument("--cursor")
    return parser.parse_args()


def main():
    try:
        args = cli()
        result = execute(args)
        print(json.dumps(result, allow_nan=False))
        if args.command == "connect" and not result["ready_for_work"]:
            return 2 if result["status"] == "needs_approval" else 1
        return 0
    except SetupError as exc:
        reason = str(exc)
    except (TypeError, AttributeError, ValueError, KeyError, RecursionError):
        reason = "invalid_data"
    except OSError:
        reason = "local_io_error"
    print(json.dumps({"status": reason, "ready_for_work": False}))
    return 1


if __name__ == "__main__":
    sys.exit(main())
