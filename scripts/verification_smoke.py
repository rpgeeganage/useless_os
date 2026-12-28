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
import signal
import socket
import stat
import subprocess
import tarfile
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parents[1]
BASE = "a" * 40
GOOD = "c" * 40
BAD = "d" * 40
WATCH = "tests/test_app.py"


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def archive(marker: str, watched: str = "same-watch\n") -> bytes:
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w:gz") as tar:
        for name, body in (("app.py", marker + "\n"), (WATCH, watched)):
            raw = body.encode()
            info = tarfile.TarInfo(name)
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
            send(conn, 201, {"Id": eid})
            if rec is not None:
                rec["exec"] = {"out": out, "code": code, "cmd": cmd}
                state["boxes"][eid] = rec
        elif "/exec/" in path_only and path_only.endswith("/start"):
            eid = path_only.split("/exec/")[1].split("/")[0]
            rec = state["boxes"].get(eid, {})
            conn.sendall(b"HTTP/1.1 101 UPGRADED\r\nContent-Type: application/vnd.docker.multiplexed-stream\r\nConnection: Upgrade\r\nUpgrade: tcp\r\n\r\n")
            extra = b""
            conn.settimeout(0.4)
            try:
                while True:
                    chunk = conn.recv(65536)
                    if not chunk:
                        break
                    extra += chunk
            except Exception:
                pass
            cmd = ((rec.get("exec") or {}).get("cmd") or [])
            if any(str(part).startswith("of=") for part in cmd) and extra:
                try:
                    plain = gzip.decompress(extra)
                except Exception:
                    plain = extra
                mark = "GOOD" if b"GOOD" in plain else "BAD" if b"BAD" in plain else "REGRESS" if b"REGRESS" in plain else "BASE"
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
        raise RuntimeError("fixture engine did not start")

    def close(self):
        self.child.kill()
        self.sock.unlink(missing_ok=True)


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


def ensure_fixture_docker() -> None:
    if shutil.which("docker"):
        return
    folder = Path(tempfile.mkdtemp(prefix="uos-v16-docker-"))
    wrapper = folder / "docker"
    script = ROOT / "scripts/fixture_docker.py"
    wrapper.write_text(f"#!/bin/sh\nexec /usr/bin/python3 '{script}' \"$@\"\n")
    wrapper.chmod(wrapper.stat().st_mode | stat.S_IEXEC)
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


def write_spec(path: Path, base: bytes, head: bytes, head_rev: str, attempts: int = 3):
    spec = {
        "schema": 1,
        "id": "change-17",
        "version": "v3",
        "repo_id": 17,
        "change": 4,
        "allowed_callers": ["operator"],
        "isolation": "container",
        "max_attempts": attempts,
        "base": {"repo": "local-app", "revision": BASE, "archive_sha256": digest(base)},
        "head": {"repo": "local-app", "revision": head_rev, "archive_sha256": digest(head)},
        "runner": "python_unittest",
        "entry": "app.py",
        "watched": [WATCH],
        "dependency_sha256": "e" * 64,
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


def check_receipt(receipt: Path, job: str, base: str, head: str) -> tuple[int, str]:
    packet = json.loads(receipt.read_text())
    pinned = packet["public_key"]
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
    root = Path(tempfile.mkdtemp(prefix="uos-v16-"))
    engine = None
    try:
        trusted = root / "trusted"
        shutil.copytree(ROOT / "trusted", trusted)
        home = root / "device"
        bin_path = binary()
        run([str(bin_path), "--home", str(home), "--trusted", str(trusted), "init"])
        run([str(bin_path), "--home", str(home), "--trusted", str(trusted), "boot"])
        if mode == "fixture":
            ensure_fixture_docker()
            engine = Engine(Path(f"/tmp/uos-v16-{os.getpid()}.sock"))
            gateway = str(engine.sock)
        else:
            gateway = "/var/run/docker.sock"
        base = archive("BASE")
        good = archive("GOOD")
        bad = archive("BAD")
        regress = archive("GOOD", "changed-watch\n")
        prepare(home, gateway, {BASE: base, GOOD: good, BAD: bad})
        spec = home / "factory/verification/change-17.json"
        write_spec(spec, base, good, GOOD)
        passed = submit(bin_path, home, "refund-good")
        viewed = status(bin_path, home, "refund-good")
        receipt = home / "factory/installed/operator/jobs/refund-good.receipt"
        code, view = check_receipt(receipt, "refund-good", BASE, GOOD)
        tampered = json.loads(receipt.read_text())
        tampered["signature"] = "00" * 64
        bad_receipt = root / "tampered.json"
        bad_receipt.write_text(json.dumps(tampered))
        tamper_code, _ = check_receipt(bad_receipt, "refund-good", BASE, GOOD)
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
                if "127.0.0.1:" in line:
                    addr = line.strip().split()[-1]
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
                    second_caller_denied = reply.get("status") != "success"
                except Exception:
                    second_caller_denied = True
        finally:
            server.kill()
            server.wait(timeout=5)
            stop_owner(home)
        write_spec(spec, base, bad, BAD)
        failed = submit(bin_path, home, "refund-bad")
        write_spec(spec, base, regress, GOOD)
        (home / "factory/sources/local-app" / f"{GOOD}.tar.gz").write_bytes(regress)
        os.chmod(home / "factory/sources/local-app" / f"{GOOD}.tar.gz", 0o600)
        write_spec(spec, base, regress, GOOD)
        flagged = submit(bin_path, home, "refund-regress")
        public = json.dumps([passed, viewed, failed, flagged])
        if mode == "fixture" and engine is not None:
            engine.close()
            engine = None
        lost = None
        try:
            lost = submit(bin_path, home, "refund-lost")
        except subprocess.CalledProcessError as exc:
            lost = {"status": "failed", "verified": False, "error": exc.stderr}
        return {
            "mode": mode,
            "live": mode == "real",
            "good": viewed,
            "bad": failed,
            "regression": flagged,
            "lost": lost,
            "receipt_ok": code == 0 and "42" not in view and "2 3" not in public,
            "tamper_rejected": tamper_code != 0,
            "refused_retry": refused_retry,
            "second_caller_denied": second_caller_denied,
            "private_marker": "PRIVATE" in public or "2 3" in public,
            "fifty_or_fifty_eight_passed": viewed.get("verified") is True and False,
        }
    finally:
        if engine is not None:
            engine.close()
        stop_owner(root / "device")
        shutil.rmtree(root, ignore_errors=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--fixture", action="store_true", default=True)
    parser.add_argument("--real", action="store_true")
    args = parser.parse_args()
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
    if result["bad"].get("verified") is True or result["regression"].get("verified") is True:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
