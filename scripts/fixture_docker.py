#!/usr/bin/python3
"""Fixture Docker CLI for the local verification harness. Talks to a unix socket."""
from __future__ import annotations

import http.client
import json
import socket
import sys


class UnixHTTP(http.client.HTTPConnection):
    def __init__(self, path: str):
        super().__init__("localhost")
        self.path = path

    def connect(self):
        sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        sock.connect(self.path)
        self.sock = sock


def request(sock: str, method: str, path: str, body: bytes | None = None, headers: dict | None = None):
    conn = UnixHTTP(sock)
    conn.request(method, path, body=body, headers=headers or {})
    response = conn.getresponse()
    payload = response.read()
    status = response.status
    conn.close()
    return status, payload


def host_and_args(argv: list[str]) -> tuple[str, list[str]]:
    host = ""
    rest = []
    index = 0
    while index < len(argv):
        if argv[index] == "--host" and index + 1 < len(argv):
            host = argv[index + 1]
            index += 2
            continue
        rest.append(argv[index])
        index += 1
    if host.startswith("unix://"):
        host = host[len("unix://") :]
    if not host:
        raise SystemExit("docker host is required")
    return host, rest


def inspect(sock: str, name: str, fmt: str) -> int:
    status, payload = request(sock, "GET", f"/containers/{name}/json")
    if status == 404:
        sys.stderr.write(f"Error: No such container: {name}\n")
        return 1
    if status != 200:
        sys.stderr.write(payload.decode() or "inspect failed\n")
        return 1
    info = json.loads(payload)
    if fmt == "{{.Id}}":
        sys.stdout.write(info["Id"] + "\n")
        return 0
    labels = (info.get("Config") or {}).get("Labels") or {}
    view = {
        "id": info.get("Id"),
        "name": info.get("Name"),
        "owner": labels.get("useless.os.sandbox"),
        "running": (info.get("State") or {}).get("Running"),
        "host": info.get("HostConfig"),
        "user": (info.get("Config") or {}).get("User"),
        "mounts": info.get("Mounts"),
    }
    sys.stdout.write(json.dumps(view) + "\n")
    return 0


def image_inspect(sock: str, name: str) -> int:
    status, payload = request(sock, "GET", f"/images/{name}/json")
    if status != 200:
        sys.stderr.write(f"Error: No such image: {name}\n")
        return 1
    info = json.loads(payload)
    sys.stdout.write(json.dumps({"id": info.get("Id"), "volumes": (info.get("Config") or {}).get("Volumes")}) + "\n")
    return 0


def run_container(sock: str, args: list[str]) -> int:
    name = ""
    index = 0
    while index < len(args):
        if args[index] == "--name" and index + 1 < len(args):
            name = args[index + 1]
            index += 2
            continue
        index += 1
    if not name:
        sys.stderr.write("container name is required\n")
        return 1
    status, payload = request(
        sock,
        "POST",
        f"/containers/create?name={name}",
        b"{}",
        {"Content-Type": "application/json"},
    )
    if status != 201:
        sys.stderr.write(payload.decode() or "create failed\n")
        return 1
    container = json.loads(payload)["Id"]
    status, payload = request(sock, "POST", f"/containers/{container}/start")
    if status not in (204, 200):
        sys.stderr.write(payload.decode() or "start failed\n")
        return 1
    sys.stdout.write(container + "\n")
    return 0


def remove(sock: str, name: str) -> int:
    status, payload = request(sock, "DELETE", f"/containers/{name}?force=1")
    if status in (204, 200):
        return 0
    sys.stderr.write(payload.decode() or "remove failed\n")
    return 1


def read_frames(raw: bytes) -> bytes:
    out = bytearray()
    offset = 0
    while offset + 8 <= len(raw):
        size = int.from_bytes(raw[offset + 4 : offset + 8], "big")
        start = offset + 8
        out.extend(raw[start : start + size])
        offset = start + size
    return bytes(out)


def execute(sock: str, workdir: str, container: str, command: list[str]) -> int:
    body = json.dumps(
        {
            "AttachStdout": True,
            "AttachStderr": True,
            "AttachStdin": True,
            "Tty": False,
            "Cmd": command,
            "WorkingDir": workdir,
        }
    ).encode()
    status, payload = request(
        sock,
        "POST",
        f"/containers/{container}/exec",
        body,
        {"Content-Type": "application/json"},
    )
    if status != 201:
        sys.stderr.write(payload.decode() or "exec create failed\n")
        return 1
    exec_id = json.loads(payload)["Id"]
    stdin = sys.stdin.buffer.read()
    start = json.dumps({"Detach": False, "Tty": False}).encode()
    conn = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    conn.connect(sock)
    header = (
        f"POST /exec/{exec_id}/start HTTP/1.1\r\n"
        "Host: localhost\r\n"
        "Content-Type: application/json\r\n"
        "Connection: Upgrade\r\n"
        "Upgrade: tcp\r\n"
        f"Content-Length: {len(start)}\r\n"
        "\r\n"
    ).encode()
    conn.sendall(header + start)
    raw = b""
    while b"\r\n\r\n" not in raw:
        chunk = conn.recv(65536)
        if not chunk:
            break
        raw += chunk
    if stdin:
        conn.sendall(stdin)
    conn.shutdown(socket.SHUT_WR)
    while True:
        chunk = conn.recv(65536)
        if not chunk:
            break
        raw += chunk
    conn.close()
    _, _, body = raw.partition(b"\r\n\r\n")
    sys.stdout.buffer.write(read_frames(body))
    status, payload = request(sock, "GET", f"/exec/{exec_id}/json")
    if status != 200:
        return 1
    return int(json.loads(payload).get("ExitCode") or 0)


def main() -> int:
    sock, args = host_and_args(sys.argv[1:])
    if args[:1] == ["version"]:
        sys.stdout.write("linux\n")
        return 0
    if args[:2] == ["image", "inspect"]:
        return image_inspect(sock, args[-1])
    if args[:1] == ["run"]:
        return run_container(sock, args[1:])
    if args[:2] == ["container", "inspect"]:
        fmt = ""
        if "--format" in args:
            fmt = args[args.index("--format") + 1]
        return inspect(sock, args[-1], fmt)
    if args[:2] == ["container", "rm"]:
        return remove(sock, args[-1])
    if args[:1] == ["exec"]:
        workdir = "/workspace"
        index = 1
        while index < len(args) and args[index].startswith("-"):
            if args[index] == "--interactive":
                index += 1
            elif args[index] == "--workdir" and index + 1 < len(args):
                workdir = args[index + 1]
                index += 2
            else:
                raise SystemExit("unsupported docker exec flag")
        if index >= len(args):
            raise SystemExit("unsupported docker exec")
        return execute(sock, workdir, args[index], args[index + 1 :])
    sys.stderr.write("unsupported docker command\n")
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
