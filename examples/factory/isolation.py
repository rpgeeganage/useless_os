"""Submit two short, independent probes through the paired sandbox API."""
import argparse
import http.client
import json
import sys
import uuid

from .submit import ISOLATION, Device, onboard, preflight, run

CHECK = """import os, pathlib, socket
assert os.geteuid() != 0
assert 'FACTORY_TEST_SENTINEL' not in os.environ
assert not os.path.exists('/var/run/docker.sock')
p = pathlib.Path('/tmp/factory-separation')
assert not p.exists()
p.write_text('temporary')
"""


def probe(backend):
    code = CHECK
    if backend in ("docker", "kata", "gvisor"):
        # Docker Desktop may expose dormant kernel tunnel devices in every namespace.
        code += """for _, name in socket.if_nameindex():
    if name != 'lo':
        flags = int(pathlib.Path('/sys/class/net', name, 'flags').read_text(), 16)
        assert flags & 1 == 0  # IFF_UP
assert not pathlib.Path('/proc/net/route').read_text().splitlines()[1:]
"""
    return {"python": code + "print('clean')", "expect": "clean"}


def check(device, isolation=None):
    status = onboard(device, "isolation", isolation) if isolation else preflight(device)
    backend = status["backend"]
    if backend not in ("docker", "kata", "gvisor", "openshell") or not status.get("ready" if isolation else "inline_python"):
        raise RuntimeError("require a connected, approved inline Python runtime")
    prefix = "probe-" + uuid.uuid4().hex[:16]
    jobs = []
    for suffix in ("first", "second"):
        name = prefix + "-" + suffix
        jobs.append(name)
        try:
            job = probe(backend)
            if isolation:
                job["isolation"] = isolation
            result = run(device, name, job, 420)
            if (result.get("status") != "completed" or result.get("backend") != backend
                    or result.get("verified") is not True or result.get("cleanup") != "clear"):
                raise RuntimeError("probe did not verify on the selected backend")
        except (OSError, http.client.HTTPException, ValueError, KeyError, RuntimeError) as exc:
            raise RuntimeError(f"Inspect factory.status for {', '.join(jobs)} before retrying. {exc}") from None
    checks = ["non_root", "no_docker_socket", "fresh_marker", "cleanup"]
    if backend in ("docker", "kata", "gvisor"):
        checks += ["no_active_non_loopback_interface", "no_ipv4_routes"]
    return {"backend": backend, "jobs": jobs, "passed": checks}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--isolation", choices=ISOLATION)
    args = parser.parse_args()
    try:
        print(json.dumps(check(Device.from_env(), args.isolation)))
    except (OSError, http.client.HTTPException, ValueError, KeyError, RuntimeError) as exc:
        print(json.dumps({"error": str(exc)}), file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
