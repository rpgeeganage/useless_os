"""Run one typed device workflow under the paired caller. The device owns the records."""
import argparse
import http.client
import json
import re
import sys

from .submit import Device, tasks


DEFAULT_READ = {"pr-check": "plan", "comparison": "reviewer", "device-continuity": "capacity",
                "infra-review": "review"}


def workflows():
    return {name: task for name, task in tasks().items() if task["onboard_scope"] == "workflow"}


def _body(workflow, ref, op, given=None):
    if workflow not in workflows():
        raise ValueError("unknown workflow")
    body = {"workflow": workflow, "ref": ref, "op": op}
    if given:
        body["input"] = given
    return json.dumps(body, separators=(",", ":"), sort_keys=True)


def _check(reply, workflow, ref, operation):
    if (not isinstance(reply, dict) or reply.get("workflow") != workflow or reply.get("ref") != ref
            or reply.get("operation") != operation or not isinstance(reply.get("result"), dict)):
        raise RuntimeError("unexpected workflow response")
    return reply


def _call(device, action, **args):
    try:
        return device.call(action, **args)
    except RuntimeError as error:
        reason = getattr(error, "reason", None)
        if isinstance(reason, str) and re.fullmatch(r"[a-z0-9_]{1,48}", reason):
            raise RuntimeError(f"{action} refused: {reason}") from None
        raise


def ready(device, workflow, ref):
    if workflow not in workflows():
        raise ValueError("unknown workflow")
    reply = _call(device, "factory.onboard", target=workflow, text=json.dumps({"ref": ref}))
    if not isinstance(reply, dict) or reply.get("task") != workflow or reply.get("ref") != ref:
        raise RuntimeError("unexpected workflow response")
    return reply


def read(device, workflow, ref, operation, op=None, given=None):
    op = op or DEFAULT_READ.get(workflow, "status")
    reply = _call(device, "factory.progress", target=operation, text=_body(workflow, ref, op, given))
    return _check(reply, workflow, ref, operation)


def write(device, workflow, ref, operation, op, given=None):
    """Send once. A lost reply is read back under the same operation name."""
    text = _body(workflow, ref, op, given)
    try:
        reply = _call(device, "factory.objective", target=operation, text=text)
    except (OSError, http.client.HTTPException):
        return read(device, workflow, ref, operation, "resume")
    return _check(reply, workflow, ref, operation)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("ready", "read", "write", "resume"))
    parser.add_argument("workflow", choices=sorted(workflows()))
    parser.add_argument("ref")
    parser.add_argument("--operation", default="status")
    parser.add_argument("--op")
    parser.add_argument("--input", action="store_true", help="read the input object from stdin")
    args = parser.parse_args()
    try:
        given = json.load(sys.stdin) if args.input else None
        device = Device.from_env()
        if args.mode == "ready":
            reply = ready(device, args.workflow, args.ref)
            print(json.dumps(reply))
            return 0 if reply.get("ready") is True else 2
        if args.mode == "resume":
            reply = read(device, args.workflow, args.ref, args.operation, "resume")
        elif args.mode == "read":
            reply = read(device, args.workflow, args.ref, args.operation, args.op, given)
        else:
            if not args.op or args.operation == "status":
                parser.error("write needs --op and a fresh --operation")
            reply = write(device, args.workflow, args.ref, args.operation, args.op, given)
        print(json.dumps(reply))
        return 0
    except (OSError, http.client.HTTPException, ValueError, KeyError, RuntimeError) as exc:
        print(json.dumps({"operation": args.operation, "error": str(exc),
                          "next": "resume the same operation before retrying"}), file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
