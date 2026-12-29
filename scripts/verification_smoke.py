#!/usr/bin/env python3
"""Disposable local verification harness. Fixture mode never claims a live engine."""
from __future__ import annotations

import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import shutil
import shlex
import signal
import socket
import subprocess
import tarfile
import tempfile
import sys
import threading
import time

ROOT = Path(__file__).resolve().parents[1]
BASE = "a" * 40
GOOD = "c" * 40
BAD = "d" * 40
REGRESS = "f" * 40
UNCHANGED = "b" * 40
WATCH = "tests/test_app.py"


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def archive(marker: str) -> bytes:
    total = {"BASE": 50, "GOOD": 42, "BAD": 58, "REGRESS": 42}[marker]
    program = f"# {marker}\nif __name__ == '__main__':\n    print({total})\n"
    library = f"def add(a, b):\n    return a {'-' if marker == 'REGRESS' else '+'} b\n"
    watched = ("import unittest\nfrom totals import add\nclass TestTotals(unittest.TestCase):\n"
               "    def test_add(self):\n        self.assertEqual(add(1, 2), 3)\n")
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w:gz") as tar:
        for name, body in (("app.py", program), ("totals.py", library),
                           ("tests/__init__.py", ""), (WATCH, watched)):
            raw = body.encode()
            info = tarfile.TarInfo("project/" + name)
            info.size = len(raw)
            tar.addfile(info, io.BytesIO(raw))
    return buf.getvalue()


FAKE = r'''
import gzip, json, os, socket, threading
sock_path, log_path = os.sys.argv[1], os.sys.argv[2]
IMAGE = "sha256:" + "ab" * 32
lock = threading.Lock()
state = {"n": 0, "boxes": {}}

def send(conn, code, body=None, raw=None, ctype="application/json"):
    payload = b"" if raw is None and body is None else (raw if raw is not None else json.dumps(body).encode())
    reason = {200: "OK", 201: "Created", 204: "No Content", 404: "Not Found", 500: "Error"}.get(code, "OK")
    hdr = f"HTTP/1.1 {code} {reason}\r\nApi-Version: 1.47\r\nOstype: linux\r\nContent-Type: {ctype}\r\nContent-Length: {len(payload)}\r\nConnection: close\r\n\r\n"
    conn.sendall(hdr.encode() + payload)

def inspect(cid, name):
    return {
        "Id": cid, "Name": "/" + name, "State": {"Running": True},
        "Config": {"User": "1000:1000", "Labels": {"useless.os.sandbox": name}},
        "HostConfig": {
            "Privileged": False, "NetworkMode": "none", "ReadonlyRootfs": True,
            "PidsLimit": 96, "Memory": 512 * 1024 * 1024, "MemorySwap": 512 * 1024 * 1024,
            "NanoCpus": 1000000000, "CapDrop": ["ALL"],
            "SecurityOpt": ["no-new-privileges:true"],
            "Tmpfs": {
                "/workspace": "rw,exec,nosuid,nodev,size=128m,uid=1000,gid=1000,mode=0700",
                "/tmp": "rw,noexec,nosuid,nodev,size=64m,mode=1777",
            },
            "Binds": None, "Devices": [], "CapAdd": None, "VolumesFrom": None, "Mounts": [],
        },
        "Mounts": [{"Type": "tmpfs"}],
    }

def suite(ok):
    result = "pass" if ok else "fail"
    status = 0 if ok else 1
    return json.dumps({"completed": 1, "discovered": 1, "status": status, "stopped": False,
                       "suite": "unittest", "tests": [{"id": "mod.Case.test_one", "result": result}]})

def handle(conn):
    data = b""
    conn.settimeout(3)
    while b"\r\n\r\n" not in data:
        chunk = conn.recv(65536)
        if not chunk:
            break
        data += chunk
    headers, _, rest = data.partition(b"\r\n\r\n")
    lines = headers.decode("latin1").split("\r\n")
    req = lines[0]
    clen = 0
    for line in lines[1:]:
        if line.lower().startswith("content-length:"):
            clen = int(line.split(":", 1)[1])
    body = rest
    while len(body) < clen:
        chunk = conn.recv(65536)
        if not chunk:
            break
        body += chunk
    parts = req.split(" ")
    method, path = parts[0], parts[1] if len(parts) > 1 else "/"
    rawpath, _, query = path.partition("?")
    bits = rawpath.split("/")
    path_only = "/" + "/".join(bits[2:]) if len(bits) >= 3 and bits[1].startswith("v1.") else rawpath
    try:
        if rawpath == "/_ping" or path_only == "/_ping":
            send(conn, 200, raw=b"OK", ctype="text/plain")
        elif path_only == "/version":
            send(conn, 200, {"Os": "linux", "ApiVersion": "1.47"})
        elif path_only.startswith("/images/") and path_only.endswith("/json"):
            send(conn, 200, {"Id": IMAGE, "Config": {"Volumes": None}})
        elif path_only == "/containers/create":
            with lock:
                state["n"] += 1
                cid = f"{state['n']:064x}"
                name = query.split("name=")[1].split("&")[0] if "name=" in query else cid
                rec = {"name": name, "id": cid, "mark": "BASE", "exec": None}
                state["boxes"][cid] = rec
                state["boxes"][name] = rec
            send(conn, 201, {"Id": cid, "Warnings": []})
        elif path_only.endswith("/start") and "/exec/" not in path_only:
            send(conn, 204, raw=b"")
        elif path_only.endswith("/wait"):
            send(conn, 200, {"StatusCode": 0})
        elif "/containers/" in path_only and path_only.endswith("/json"):
            ident = path_only.split("/containers/")[1].split("/")[0]
            rec = state["boxes"].get(ident)
            if not rec:
                send(conn, 404, {"message": "No such container: " + ident})
            else:
                send(conn, 200, inspect(rec["id"], rec["name"]))
        elif path_only.endswith("/exec") and method == "POST":
            ident = path_only.split("/containers/")[1].split("/")[0]
            rec = state["boxes"].get(ident)
            cmd = json.loads(body.decode() or "{}").get("Cmd") or []
            joined = " ".join(cmd)
            out, code = b"", 0
            mark = rec.get("mark") if rec else "BASE"
            if "tarfile" in joined or any("source.tar.gz" in part for part in cmd):
                out = b'{"files":{},"executable":[]}\n'
            elif "unittest" in joined or "Recorder" in joined:
                ok = "REGRESS" not in mark
                out = suite(ok).encode()
                code = 0 if ok else 1
            elif cmd[-1:] == ["app.py"] or (cmd and cmd[-1] == "app.py"):
                out = {"BASE": b"50\n", "BAD": b"58\n", "GOOD": b"42\n", "REGRESS": b"42\n"}.get(mark, b"50\n")
            state["n"] += 1
            eid = f"{state['n']:064x}"
            if rec is not None:
                rec["exec"] = {"out": out, "code": code, "cmd": cmd}
                state["boxes"][eid] = rec
            send(conn, 201, {"Id": eid})
        elif "/exec/" in path_only and path_only.endswith("/start"):
            eid = path_only.split("/exec/")[1].split("/")[0]
            rec = state["boxes"].get(eid, {})
            conn.sendall(b"HTTP/1.1 101 UPGRADED\r\nContent-Type: application/vnd.docker.multiplexed-stream\r\nConnection: Upgrade\r\nUpgrade: tcp\r\n\r\n")
            # fixture_docker half-closes stdin. Only EOF completes the upload.
            extra = bytearray()
            conn.settimeout(15)
            while chunk := conn.recv(65536):
                extra.extend(chunk)
                if len(extra) > 24 * 1024 * 1024:
                    raise ValueError("oversized fixture input")
            cmd = ((rec.get("exec") or {}).get("cmd") or [])
            if "of=/workspace/source.tar.gz" in cmd:
                try:
                    plain = gzip.decompress(bytes(extra))
                    mark, = [key for key in ("GOOD", "BAD", "REGRESS", "BASE")
                             if ("# " + key + "\n").encode() in plain]
                except Exception:
                    rec["exec"]["code"] = 1
                else:
                    rec["mark"] = mark
                    parent = state["boxes"].get(rec.get("id"))
                    if parent is not None:
                        parent["mark"] = mark
            out = (rec.get("exec") or {}).get("out", b"")
            if out:
                conn.sendall(bytes([1, 0, 0, 0]) + len(out).to_bytes(4, "big") + out)
        elif "/exec/" in path_only and path_only.endswith("/json"):
            eid = path_only.split("/exec/")[1].split("/")[0]
            rec = state["boxes"].get(eid, {})
            send(conn, 200, {"ExitCode": (rec.get("exec") or {}).get("code", 0), "Running": False, "ID": eid})
        elif method == "DELETE" and "/containers/" in path_only:
            ident = path_only.split("/containers/")[1].split("/")[0]
            rec = state["boxes"].pop(ident, None)
            if rec:
                state["boxes"].pop(rec["name"], None)
                state["boxes"].pop(rec["id"], None)
            send(conn, 204, raw=b"")
        else:
            send(conn, 404, {"message": "No such container: " + path_only})
    finally:
        try:
            conn.shutdown(socket.SHUT_RDWR)
        except Exception:
            pass
        conn.close()

srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
try:
    os.unlink(sock_path)
except FileNotFoundError:
    pass
srv.bind(sock_path)
srv.listen(64)
open(log_path, "w").write("ready")
while True:
    conn, _ = srv.accept()
    threading.Thread(target=handle, args=(conn,), daemon=True).start()
'''


class Engine:
    def __init__(self, sock: Path):
        self.sock = sock
        self.script = sock.with_suffix(".py")
        self.log = sock.with_suffix(".ready")
        self.script.write_text(FAKE)
        self.child = subprocess.Popen(
            ["python3", str(self.script), str(sock), str(self.log)],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        for _ in range(50):
            if sock.exists() and self.log.exists():
                return
            time.sleep(0.02)
        self.close()
        raise RuntimeError("fixture engine did not start")

    def close(self):
        self.child.kill()
        self.child.wait(timeout=5)
        self.sock.unlink(missing_ok=True)
        self.script.unlink(missing_ok=True)
        self.log.unlink(missing_ok=True)


def binary() -> Path:
    built = ROOT / "target/debug/useless"
    if built.is_file():
        return built
    subprocess.check_call(["cargo", "build", "--locked", "--quiet"], cwd=ROOT)
    return built


def verifier() -> list[str]:
    built = ROOT / "target/debug/examples/verify_check"
    if built.is_file():
        return [str(built)]
    subprocess.check_call(["cargo", "build", "--locked", "--quiet", "--example", "verify_check"], cwd=ROOT)
    return [str(built)]


def run(cmd, **kwargs):
    return subprocess.check_output(cmd, cwd=ROOT, text=True, **kwargs)


def ensure_fixture_docker(folder: Path) -> None:
    folder.mkdir(mode=0o700)
    wrapper = folder / "docker"
    script = ROOT / "scripts/fixture_docker.py"
    wrapper.write_text(f'#!/bin/sh\nexec {shlex.join([sys.executable, "-B", str(script)])} "$@"\n')
    wrapper.chmod(0o700)
    os.environ["PATH"] = str(folder) + os.pathsep + os.environ.get("PATH", "")


def stop_owner(home: Path) -> None:
    pid_path = home / "owner.pid"
    if not pid_path.is_file():
        return
    try:
        pid = int(pid_path.read_text().strip())
    except ValueError:
        return
    for sig in (signal.SIGTERM, signal.SIGKILL):
        try:
            os.kill(pid, sig)
        except ProcessLookupError:
            return
        for _ in range(50):
            try:
                os.kill(pid, 0)
            except ProcessLookupError:
                return
            time.sleep(0.02)


def write_spec(path: Path, base: bytes, head: bytes, head_rev: str, attempts: int = 3, change: int = 4):
    spec = {
        "schema": 1,
        "id": "change-17",
        "version": "v3",
        "repo_id": 17,
        "change": change,
        "allowed_callers": ["operator"],
        "isolation": "container",
        "max_attempts": attempts,
        "base": {"repo": "local-app", "revision": BASE, "archive_sha256": digest(base)},
        "head": {"repo": "local-app", "revision": head_rev, "archive_sha256": digest(head)},
        "runner": "python_unittest",
        "entry": "app.py",
        "watched": [WATCH],
        "dependency_sha256": digest(b""),
        "suite": "sales-fix",
        "cases": [{"id": "fix-total", "kind": "fix", "input": "2 3", "expect": "42"}],
    }
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(spec))
    os.chmod(path, 0o600)


def prepare(home: Path, gateway: str, archives: dict[str, bytes]):
    factory = home / "factory"
    factory.mkdir(parents=True, exist_ok=True)
    (factory / "runtime.json").write_text(json.dumps({
        "backend": "docker",
        "gateway": gateway,
        "image": "builder",
        "repositories": ["local:local-app"],
    }))
    for revision, blob in archives.items():
        dest = factory / "sources/local-app" / f"{revision}.tar.gz"
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(blob)
        os.chmod(dest, 0o600)


def submit(bin_path: Path, home: Path, name: str) -> dict:
    raw = run([
        str(bin_path), "--home", str(home), "--trusted", str(home.parent / "trusted"),
        "do", "factory.submit", name, "--text",
        '{"verification":"change-17","version":"v3","isolation":"container"}',
    ])
    return json.loads(raw)


def status(bin_path: Path, home: Path, name: str) -> dict:
    raw = run([
        str(bin_path), "--home", str(home), "--trusted", str(home.parent / "trusted"),
        "do", "factory.status", name,
    ])
    return json.loads(raw)


def check_receipt(receipt: Path, job: str, base: str, head: str, pinned: str) -> tuple[int, str]:
    proc = subprocess.run(
        [*verifier(), job, "v3", base, head, pinned],
        input=receipt.read_bytes(),
        cwd=ROOT,
        capture_output=True,
    )
    return proc.returncode, proc.stdout.decode()


def exercise(mode: str) -> dict:
    if mode == "real":
        try:
            probe = subprocess.run(["docker", "info"], capture_output=True)
        except FileNotFoundError:
            raise SystemExit("real engine unavailable") from None
        if probe.returncode != 0:
            raise SystemExit("real engine unavailable")
    root = Path(tempfile.mkdtemp(prefix="uos-v16-", dir="/tmp"))
    search = os.environ.get("PATH", "")
    engine = None
    try:
        trusted = root / "trusted"
        shutil.copytree(ROOT / "trusted", trusted)
        home = root / "device"
        bin_path = binary()
        run([str(bin_path), "--home", str(home), "--trusted", str(trusted), "init"])
        run([str(bin_path), "--home", str(home), "--trusted", str(trusted), "boot"])
        if mode == "fixture":
            ensure_fixture_docker(root / "tools")
            engine = Engine(root / "engine.sock")
            gateway = str(engine.sock)
        else:
            gateway = "/var/run/docker.sock"
        base = archive("BASE")
        good = archive("GOOD")
        bad = archive("BAD")
        regress = archive("REGRESS")
        prepare(home, gateway, {BASE: base, GOOD: good, BAD: bad, REGRESS: regress, UNCHANGED: base})
        spec = home / "factory/verification/change-17.json"
        write_spec(spec, base, good, GOOD)
        passed = submit(bin_path, home, "refund-good")
        viewed = status(bin_path, home, "refund-good")
        receipt = home / "factory/installed/operator/jobs/refund-good.receipt"
        pinned = ed25519_public((home / SIGNER).read_bytes())
        code, view = check_receipt(receipt, "refund-good", BASE, GOOD, pinned)
        tampered = json.loads(receipt.read_text())
        tampered["signature"] = "00" * 64
        bad_receipt = root / "tampered.json"
        bad_receipt.write_text(json.dumps(tampered))
        tamper_code, _ = check_receipt(bad_receipt, "refund-good", BASE, GOOD, pinned)
        refused_retry = False
        try:
            run([
                str(bin_path), "--home", str(home), "--trusted", str(home.parent / "trusted"),
                "do", "factory.submit", "refund-good", "--text",
                '{"verification":"change-17","version":"v4","isolation":"container"}',
            ])
        except subprocess.CalledProcessError:
            refused_retry = True
        second_caller_denied = False
        enrolled = subprocess.check_output(
            [str(bin_path), "--home", str(home), "--trusted", str(home.parent / "trusted"), "enroll", "observer"],
            text=True,
            env={**os.environ, "USELESS_AUTH_PASSPHRASE": "fixture-pass"},
        )
        token = next(line.split(":", 1)[1] for line in enrolled.splitlines() if line.startswith("observer:"))
        server = subprocess.Popen(
            [str(bin_path), "--home", str(home), "--trusted", str(home.parent / "trusted"), "web", "--listen", "127.0.0.1:0"],
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
        )
        try:
            addr = ""
            for _ in range(50):
                line = server.stdout.readline()
                if not line:
                    break
                if line.startswith("web http://127.0.0.1:"):
                    addr = line.strip().removeprefix("web http://")
                    break
            if addr:
                import urllib.request
                payload = json.dumps({
                    "type": "ACTION", "session_id": "v16", "seq": 1, "tool_call_id": "v16",
                    "tool": "factory.submit",
                    "args": {"target": "refund-other", "text": '{"verification":"change-17","version":"v3","isolation":"container"}'},
                }).encode()
                req = urllib.request.Request(
                    "http://" + addr + "/a2c",
                    payload,
                    {"Authorization": "Bearer " + token, "Content-Type": "application/json"},
                )
                try:
                    with urllib.request.urlopen(req, timeout=10) as response:
                        reply = json.loads(response.read())
                    second_caller_denied = (
                        reply.get("type") == "TOOL_RESULT" and reply.get("tool_call_id") == "v16"
                        and reply.get("session_id") == "v16" and reply.get("status") == "error"
                        and "verification_unavailable" in json.dumps(reply)
                        and not any((home / "factory/installed").glob("*/jobs/refund-other.json"))
                    )
                except urllib.error.HTTPError as exc:
                    exc.close()
        finally:
            server.kill()
            server.wait(timeout=5)
            stop_owner(home)
        write_spec(spec, base, bad, BAD)
        failed = submit(bin_path, home, "refund-bad")
        write_spec(spec, base, regress, REGRESS)
        flagged = submit(bin_path, home, "refund-regress")
        # Separate synthetic changes isolate the control and outage from the
        # three-attempt ledger used by the proposed revisions above.
        write_spec(spec, base, base, UNCHANGED, change=5)
        unchanged = submit(bin_path, home, "refund-unchanged")
        public = json.dumps([passed, viewed, failed, flagged, unchanged])
        lost = None
        if mode == "fixture" and engine is not None:
            engine.close()
            engine = None
            write_spec(spec, base, good, GOOD, change=6)
            try:
                lost = submit(bin_path, home, "refund-lost")
            except subprocess.CalledProcessError:
                lost = {"status": "failed", "verified": False}
        return {
            "mode": mode,
            "live": mode == "real",
            "good": viewed,
            "unchanged": unchanged,
            "bad": failed,
            "regression": flagged,
            "lost": lost,
            "receipt_ok": code == 0 and "42" not in view and "2 3" not in public,
            "tamper_rejected": tamper_code != 0,
            "refused_retry": refused_retry,
            "second_caller_denied": second_caller_denied,
            "private_marker": "PRIVATE" in public or "2 3" in public,
            "fifty_or_fifty_eight_passed": any(row.get("verified") is True for row in (unchanged, failed)),
        }
    finally:
        os.environ["PATH"] = search
        if engine is not None:
            engine.close()
        stop_owner(root / "device")
        shutil.rmtree(root, ignore_errors=True)


SIGNER = "factory/provenance.key"
STATE = "factory/verification"
LEDGER = STATE + "/ledger/17-4-sales-fix.json"


class RestoreRefused(RuntimeError):
    pass


def private_write(path: Path, data: bytes, mode: int = 0o600) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(fd, "wb") as handle:
        handle.write(data)
        os.fchmod(handle.fileno(), mode)


def ed25519_public(seed: bytes) -> str:
    """Derive the public half of a stored seed so a restore can prove identity."""
    p = 2**255 - 19
    d = -121665 * pow(121666, p - 2, p) % p

    def add(a, b):
        x = (a[1] - a[0]) * (b[1] - b[0]) % p
        y = (a[1] + a[0]) * (b[1] + b[0]) % p
        c = 2 * d * a[3] * b[3] % p
        z = 2 * a[2] * b[2] % p
        e, f, g, h = y - x, z - c, z + c, y + x
        return (e * f % p, g * h % p, f * g % p, e * h % p)

    gy = 4 * pow(5, p - 2, p) % p
    xx = (gy * gy - 1) * pow(d * gy * gy + 1, p - 2, p) % p
    gx = pow(xx, (p + 3) // 8, p)
    if (gx * gx - xx) % p:
        gx = gx * pow(2, (p - 1) // 4, p) % p
    if gx & 1:
        gx = p - gx
    scalar = int.from_bytes(hashlib.sha512(seed).digest()[:32], "little")
    scalar = (scalar & ((1 << 254) - 8)) | (1 << 254)
    point, base = (0, 1, 1, 0), (gx, gy, 1, gx * gy % p)
    while scalar:
        if scalar & 1:
            point = add(point, base)
        base = add(base, base)
        scalar >>= 1
    inv = pow(point[2], p - 2, p)
    x, y = point[0] * inv % p, point[1] * inv % p
    return (y | ((x & 1) << 255)).to_bytes(32, "little").hex()


def home_files(home: Path) -> dict[str, Path]:
    found = {}
    for path in sorted(home.rglob("*")):
        relative = path.relative_to(home).as_posix()
        if path.is_symlink():
            raise RestoreRefused("symlink")
        if path.is_dir() or (path.name.startswith("owner.") and relative != "owner.key"):
            continue
        if relative.startswith("workspace/") or relative.endswith(".box"):
            continue
        if path.is_file() and relative != SIGNER:
            found[relative] = path
    return found


def approvals(files: dict[str, str]) -> dict[str, str]:
    prefix = STATE + "/"
    return {name: pin for name, pin in files.items()
            if name.startswith(prefix) and name.count("/") == 2 and name.endswith(".json")}


def backup(home: Path, dest: Path, custodian: Path, interrupt: int | None = None) -> dict:
    """Copy a stopped home. The manifest is written last and the signer travels separately."""
    if (home / "owner.pid").exists():
        raise RestoreRefused("verifier running")
    seed = (home / SIGNER).read_bytes()
    dest.mkdir(mode=0o700)
    files, readable = {}, []
    for index, (name, path) in enumerate(home_files(home).items()):
        if interrupt is not None and index >= interrupt:
            raise RestoreRefused("interrupted")
        data = path.read_bytes()
        private_write(dest / "files" / name, data)
        files[name] = digest(data)
        if path.stat().st_mode & 0o044:
            readable.append(name)
    manifest = json.dumps({"signer": ed25519_public(seed), "files": files, "readable": readable},
                          sort_keys=True).encode()
    private_write(dest / "manifest.json", manifest)
    private_write(custodian, seed)
    return {"manifest": digest(manifest), "signer": ed25519_public(seed), "approvals": approvals(files)}


def restore(source: Path, home: Path, custodian: Path, trust: dict) -> dict:
    """Restore into a new home only. Pending checks are reported and never reissued."""
    if home.exists() or home.is_symlink():
        raise RestoreRefused("occupied home")
    try:
        raw = (source / "manifest.json").read_bytes()
        if digest(raw) != trust.get("manifest"):
            raise RestoreRefused("partial backup")
        manifest = json.loads(raw)
        files = manifest["files"]
        if SIGNER in files or any(Path(n).is_absolute() or ".." in Path(n).parts or n.startswith("workspace/")
                                  for n in files):
            raise RestoreRefused("unexpected path")
        staged = {name: (source / "files" / name).read_bytes() for name in files}
    except (OSError, ValueError, KeyError, TypeError):
        raise RestoreRefused("partial backup") from None
    if any(digest(staged[n]) != files[n] for n in files):
        raise RestoreRefused("partial backup")
    if not trust.get("approvals") or approvals(files) != trust["approvals"]:
        raise RestoreRefused("missing approval")
    try:
        seed = custodian.read_bytes()
    except OSError:
        raise RestoreRefused("wrong identity") from None
    if len(seed) != 32 or not ed25519_public(seed) == manifest["signer"] == trust.get("signer"):
        raise RestoreRefused("wrong identity")
    stage = Path(tempfile.mkdtemp(prefix=".restore-", dir=home.parent))
    try:
        readable = set(manifest.get("readable", []))
        for name, data in {**staged, SIGNER: seed}.items():
            private_write(stage / name, data, 0o644 if name in readable else 0o600)
        (stage / "workspace").mkdir(mode=0o700)
        if home.exists():
            raise RestoreRefused("occupied home")
        os.rename(stage, home)
    finally:
        shutil.rmtree(stage, ignore_errors=True)
    journal = [Path(n).stem for n in files if n.startswith(STATE + "/journal/")]
    pending = [name for name in journal if f"{STATE}/receipts/{name}.json" not in files]
    return {"pending": pending, "reissued": 0}


def device(bin_path: Path, home: Path, *args, **kwargs) -> str:
    return run([str(bin_path), "--home", str(home), "--trusted", str(home.parent / "trusted"), *args],
               stderr=subprocess.PIPE, timeout=60, **kwargs)


def caller_status(bin_path: Path, home: Path, tokens: list[str]) -> list[int]:
    import urllib.error
    import urllib.request
    env = {**os.environ, "USELESS_VERIFIER": "1"}
    server = subprocess.Popen(
        [str(bin_path), "--home", str(home), "--trusted", str(home.parent / "trusted"),
         "web", "--listen", "127.0.0.1:0"],
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, env=env, cwd=ROOT)
    try:
        addr = server.stdout.readline().strip().removeprefix("web http://")
        codes = []
        for token in tokens:
            request = urllib.request.Request(f"http://{addr}/a2c/tools",
                                             headers={"Authorization": "Bearer " + token})
            try:
                with urllib.request.urlopen(request, timeout=20) as reply:
                    codes.append(reply.status)
            except urllib.error.HTTPError as error:
                codes.append(error.code)
                error.close()
        return codes
    finally:
        server.kill()
        server.wait(timeout=10)
        server.stdout.close()
        stop_owner(home)


def refusal(call) -> str | None:
    try:
        call()
    except RestoreRefused as error:
        return str(error)
    return None


def pinned_readback(receipt: Path, job: str, pinned: str) -> dict:
    proc = subprocess.run([*verifier(), job, "v3", BASE, GOOD, pinned], input=receipt.read_bytes(),
                          cwd=ROOT, capture_output=True, timeout=30)
    return json.loads(proc.stdout) if proc.stdout else {}


def rehearse_restore() -> dict:
    root = Path(tempfile.mkdtemp(prefix="uos-a12-")).resolve()
    home, fresh = root / "device", root / "restored"
    search = os.environ.get("PATH", "")
    try:
        shutil.copytree(ROOT / "trusted", root / "trusted")
        bin_path = binary()
        verifier()
        tools = root / "tools"
        tools.mkdir()
        (tools / "docker").write_text("#!/bin/sh\nexit 1\n")
        (tools / "docker").chmod(0o700)
        (tools / "python3").symlink_to(sys.executable)
        os.environ["PATH"] = str(tools) + os.pathsep + "/usr/bin:/bin"
        device(bin_path, home, "init")
        device(bin_path, home, "boot")
        base, good = archive("BASE"), archive("GOOD")
        prepare(home, str(root / "absent.sock"), {BASE: base, GOOD: good})
        spec = home / STATE / "change-17.json"
        write_spec(spec, base, good, GOOD, attempts=1)
        withdrawn = {**json.loads(spec.read_text()), "id": "change-18", "change": 5}
        private_write(home / STATE / "change-18.json", json.dumps(withdrawn).encode())
        request = '{"verification":"change-17","version":"v3","isolation":"container"}'

        def submit_check(target, name, text=request):
            return json.loads(device(bin_path, target, "do", "factory.submit", name, "--text", text))

        submit_check(home, "refund-old")
        receipt = f"{STATE}/receipts/refund-old.json"
        issued = device(bin_path, home, "enroll", "keeper", "retired",
                        env={**os.environ, "USELESS_AUTH_PASSPHRASE": "fixture-pass"})
        tokens = dict(line.split(":", 1) for line in issued.splitlines()[1:])
        device(bin_path, home, "enroll", "--revoke", "retired")
        (home / STATE / "change-18.json").unlink()
        pending = {"name": "refund-pending", "binding": {"base": BASE, "head": GOOD},
                   "request": json.loads(request)}
        private_write(home / STATE / "journal/refund-pending.json", json.dumps(pending).encode())
        private_write(home / "workspace/scratch", b"worker")
        stop_owner(home)
        (home / "owner.pid").unlink(missing_ok=True)

        custodian = root / "custodian"
        result = {"interrupted": refusal(lambda: backup(home, root / "partial", root / "unused", interrupt=20))}
        trust = backup(home, root / "backup", custodian)
        signer_separate = not (root / "backup/files" / SIGNER).exists()
        private_write(root / "stranger", os.urandom(32))
        probe = root / "probe"
        result["partial"] = refusal(lambda: restore(root / "partial", probe, custodian, trust))
        torn = root / "torn"
        shutil.copytree(root / "backup", torn)
        (torn / "files" / LEDGER).write_bytes(b"{")
        result["torn"] = refusal(lambda: restore(torn, probe, custodian, trust))
        result["identity"] = refusal(lambda: restore(root / "backup", probe, root / "stranger", trust))
        result["approval"] = refusal(lambda: restore(root / "backup", probe, custodian, {**trust, "approvals": {}}))
        result["occupied"] = refusal(lambda: restore(root / "backup", home, custodian, trust))
        result["probe_untouched"] = not probe.exists()
        result["signer_separate"] = signer_separate
        result["private_backup"] = not (root / "backup").stat().st_mode & 0o077

        restored = restore(root / "backup", fresh, custodian, trust)
        result["pending"] = restored["pending"]
        result["worker_storage_empty"] = not any((fresh / "workspace").iterdir())
        ledger = (fresh / LEDGER).read_bytes()
        device(bin_path, fresh, "boot")
        result["readback"] = pinned_readback(fresh / receipt, "refund-old", trust["signer"]).get("signature_verified")
        result["stranger_readback"] = pinned_readback(fresh / receipt, "refund-old", "00" * 32).get(
            "signature_verified", False)
        result["duplicate_status"] = submit_check(fresh, "refund-old")["status"]
        result["exhausted"] = submit_check(fresh, "refund-again")["status"]
        try:
            submit_check(fresh, "refund-withdrawn", request.replace("change-17", "change-18"))
            result["withdrawn_refused"] = False
        except subprocess.CalledProcessError:
            result["withdrawn_refused"] = True
        result["keeper_code"], result["revoked_code"] = caller_status(
            bin_path, fresh, [tokens["keeper"], tokens["retired"]])
        result["ledger_retained"] = (fresh / LEDGER).read_bytes() == ledger
        jobs = fresh / "factory/installed/operator/jobs"
        result["reissued"] = restored["reissued"] + int((jobs / "refund-pending.json").exists())
        private_write(fresh / STATE / "change-19.json", json.dumps({**withdrawn, "id": "change-19", "change": 6}).encode())
        submit_check(fresh, "refund-next", request.replace("change-17", "change-19"))
        renewed = fresh / STATE / "receipts/refund-next.json"
        result["same_signer"] = pinned_readback(renewed, "refund-next", trust["signer"]).get("signature_verified")
        return result
    finally:
        for target in (home, fresh):
            stop_owner(target)
        os.environ["PATH"] = search
        shutil.rmtree(root, ignore_errors=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--fixture", action="store_true", default=True)
    parser.add_argument("--real", action="store_true")
    parser.add_argument("--restore", action="store_true")
    args = parser.parse_args()
    if args.restore and not args.real:
        print(json.dumps(rehearse_restore(), indent=2))
        return
    mode = "real" if args.real else "fixture"
    result = exercise(mode)
    print(json.dumps(result, indent=2))
    if result["mode"] == "fixture" and result["live"]:
        raise SystemExit("fixture marked live")
    if (
        not result["receipt_ok"]
        or not result["tamper_rejected"]
        or result["private_marker"]
        or not result["refused_retry"]
        or not result["second_caller_denied"]
    ):
        raise SystemExit(1)
    if result["good"].get("verified") is not True:
        raise SystemExit(1)
    if any(result[name].get("verified") is not False for name in ("unchanged", "bad", "regression")):
        raise SystemExit(1)
    if mode == "fixture" and result["lost"].get("verified") is True:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
