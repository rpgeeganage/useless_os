"""Run one embedded workflow handler over a device-supplied context."""
import json
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parent
sys.path[:0] = [str(ROOT), str(ROOT / "scripts")]


class Refuse(Exception):
    pass


def fields(value, required=(), optional=()):
    if not isinstance(value, dict) or not set(required) <= set(value) <= set(required) | set(optional):
        raise Refuse("invalid_workflow_request")
    return value


def role(ctx, *names):
    if not any(name in ctx["roles"] for name in names):
        raise Refuse("role_required")


def main():
    import driver
    import handler
    ctx = json.load(sys.stdin)
    ctx["state"] = ctx["state"] or {}
    ctx["effects"] = []
    try:
        view = handler.handle(ctx)
        result = {"view": view, "state": ctx["state"], "effects": ctx["effects"]}
    except driver.Refuse as error:
        reason = str(error)
        result = {"error": reason if re.fullmatch(r"[a-z0-9_]{1,48}", reason) else "workflow_refused"}
    except (Exception, SystemExit):
        result = {"error": "workflow_refused"}
    sys.stdout.write(json.dumps(result, separators=(",", ":")))


if __name__ == "__main__":
    main()
