"""Submit one factory job over A2C or collect its result. Python standard library only."""
import argparse
import http.client
import json
import os
from pathlib import Path
import sys
import time
from urllib.parse import urlsplit
import uuid


class Device:
    def __init__(self, endpoint, token):
        url = urlsplit(endpoint)
        if not url.hostname or url.username is not None or url.path not in ("", "/") or url.query or url.fragment:
            raise ValueError("USELESS_OS_URL must be a device origin")
        if url.scheme == "https":
            connection = http.client.HTTPSConnection
        elif url.scheme == "http" and url.hostname in {"localhost", "127.0.0.1", "::1"}:
            connection = http.client.HTTPConnection
        else:
            raise ValueError("use HTTPS or an HTTP loopback tunnel")
        if not token or not token.isascii() or not token.isprintable():
            raise ValueError("invalid token file")
        self.connect = lambda: connection(url.hostname, url.port, timeout=45)
        self.headers = {"Authorization": "Bearer " + token, "Content-Type": "application/json"}
        self.session = uuid.uuid4().hex
        self.seq = 0

    def request(self, path, payload=None):
        # Never follow redirects with a credential.
        client = self.connect()
        try:
            body = None if payload is None else json.dumps(payload).encode()
            client.request("GET" if body is None else "POST", path, body, self.headers)
            response = client.getresponse()
            if response.status != 200:
                raise RuntimeError(f"device returned HTTP {response.status}")
            return json.loads(response.read(1024 * 1024))
        finally:
            client.close()

    def call(self, action, **args):
        self.seq += 1
        reply = self.request("/a2c", {
            "type": "ACTION", "seq": self.seq, "session_id": self.session,
            "tool_call_id": uuid.uuid4().hex, "tool": action, "args": args,
        })
        if reply.get("status") != "success":
            raise RuntimeError(f"{action} denied or unavailable")
        return json.loads(reply["output"])


def run(device, name, job, timeout):
    if job is not None:
        if not isinstance(job, dict):
            raise ValueError("expected a JSON object on stdin")
        if "pipeline" in job:
            tool = "factory.event" if "event" in job else "factory.execute"
        elif "goal" in job:
            tool = "factory.solve"
        else:
            tool = "sandbox.run" if "python" in job else "factory.submit"
        available = {item["name"] for item in device.request("/a2c/tools")["tools"]}
        if {"sandbox.status", tool, "factory.status"} - available:
            raise RuntimeError("missing factory permissions")
        gateway = device.call("sandbox.status")
        if gateway["status"] != "connected":
            raise RuntimeError("sandbox runtime unavailable")
        if tool == "factory.submit" and isinstance(job.get("source"), dict):
            backend = gateway.get("backend")
            if backend not in ("docker", "openshell", "kata"):
                raise RuntimeError("unknown sandbox backend")
            if job["source"].get("backend", backend) != backend:
                raise RuntimeError("requested backend does not match the device")
            job = {**job, "source": {**job["source"], "backend": backend}}
        if tool == "factory.solve" and gateway.get("generate_python") is not True:
            raise RuntimeError("Python generation is disabled")
        if tool == "sandbox.run" and gateway.get("inline_python") is not True:
            raise RuntimeError("inline Python is disabled")
        report = device.call(tool, target=name, text=json.dumps(job, separators=(",", ":"), ensure_ascii=False))
    else:
        report = device.call("factory.status", target=name)
    deadline = time.monotonic() + timeout
    while report["status"] in ("queued", "running") and time.monotonic() < deadline:
        time.sleep(1)
        report = device.call("factory.status", target=name)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("name", nargs="?", help="unique lowercase job name")
    action = parser.add_mutually_exclusive_group()
    action.add_argument("--discover", action="store_true", help="list approved pipelines and device limits")
    action.add_argument("--artifact", choices=("manifest", "files", "patch", "sbom"))
    action.add_argument("--publish", metavar="PATCH_SHA256", help="request an authorized branch or draft PR")
    action.add_argument("--recover", action="store_true", help="recheck an interrupted candidate, if available")
    action.add_argument("--resume", action="store_true", help="read an existing job without submitting")
    parser.add_argument("--wait", type=int, default=900, help="seconds to poll, zero returns immediately")
    args = parser.parse_args()
    if args.discover == (args.name is not None):
        parser.error("supply a job name unless using --discover")
    try:
        device = Device(os.getenv("USELESS_OS_URL", "http://127.0.0.1:8787"),
                        Path(os.environ["USELESS_OS_TOKEN_FILE"]).read_text().strip())
        if args.discover:
            print(json.dumps(device.call("factory.discover")))
            return 0
        if args.artifact or args.publish is not None:
            method = "factory.artifacts" if args.artifact else "factory.publish"
            print(json.dumps(device.call(method, target=args.name, text=args.artifact or args.publish)))
            return 0
        if args.recover:
            device.call("factory.resume", target=args.name)
        job = None if args.resume or args.recover else json.load(sys.stdin)
        if job is None and not (args.resume or args.recover):
            raise ValueError("expected a JSON object")
        report = run(device, args.name, job, args.wait)
    except (OSError, http.client.HTTPException, ValueError, KeyError, RuntimeError) as exc:
        print(json.dumps({"name": args.name, "error": str(exc), "next": "check factory.status before retrying"}),
              file=sys.stderr)
        return 2
    print(json.dumps(report))
    if report.get("cleanup") != "clear" or report["status"] in ("queued", "running", "interrupted"):
        return 2
    return 0 if report["status"] == "completed" and report.get("verified") is not False else 1


if __name__ == "__main__":
    sys.exit(main())
