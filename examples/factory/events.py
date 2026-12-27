"""Feed a trusted monitor's sanitized JSON lines into one operator-selected pipeline."""
import argparse
from hashlib import sha256
import http.client
import json
import sys

from .submit import Device, ISOLATION, completion, run


def forward(device, pipeline, record, *, isolation=None):
    if not isinstance(record, dict) or set(record) != {"id", "event", "signal"}:
        raise ValueError("expected id, event and signal only")
    if not all(isinstance(v, str) and v.strip() for v in record.values()):
        raise ValueError("expected nonempty strings")
    if record["event"] not in ("alert", "test_failure", "github_issue"):
        raise ValueError("unsupported event")
    if len(record["signal"].encode()) > 4096 or len(record["id"].encode()) > 256:
        raise ValueError("record too large")
    identity = [pipeline, record["event"], record["id"]]
    name = "incident-" + sha256(json.dumps(identity).encode()).hexdigest()[:32]
    work = {"pipeline": pipeline, "event": record["event"], "signal": record["signal"]}
    if isolation is not None:
        work["isolation"] = isolation
    report = run(device, name, work, 0)
    return {"name": name, "status": report["status"], "outcome": completion(report, 0)[0]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pipeline")
    parser.add_argument("--isolation", choices=ISOLATION)
    args = parser.parse_args()
    try:
        device = Device.from_env()
    except (OSError, http.client.HTTPException, ValueError) as exc:
        print(json.dumps({"error": str(exc)}), file=sys.stderr)
        return 2
    code = 0
    for line in sys.stdin:
        try:
            receipt = forward(device, args.pipeline, json.loads(line), isolation=args.isolation)
            print(json.dumps(receipt), flush=True)
            if receipt["outcome"] != "completed":
                code = max(code, 1 if receipt["outcome"] in ("failed", "cancelled", "verification_failed") else 2)
        except (OSError, http.client.HTTPException, ValueError, RuntimeError, KeyError):
            print('{"error":"check incident input, permissions and factory.jobs"}', file=sys.stderr, flush=True)
            code = 2
    return code


if __name__ == "__main__":
    sys.exit(main())
