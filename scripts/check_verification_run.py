#!/usr/bin/env python3
"""Validate a saved conformance record and host manifest. Does not execute commands."""
import json
import re
import sys

FULL_STAGES = (
    "onboarding",
    "isolation",
    "failure-gate",
    "lifecycle",
    "repair-recovery-evidence",
    "five-builders",
)
MANIFEST_FIELDS = (
    "os",
    "architecture",
    "revision",
    "image_id",
    "backend",
    "daemon",
    "account_separation",
    "simulated",
)
REV_RE = re.compile(r"[0-9a-f]{40}\Z")


class RecordError(Exception):
    def __init__(self, code):
        self.code = code
        super().__init__(code)


def load(path):
    with open(path, encoding="utf-8") as stream:
        return json.load(stream)


def _nonempty(value):
    return isinstance(value, str) and value.strip() != ""


def validate(record, manifest):
    if not isinstance(record, dict) or not isinstance(manifest, dict):
        raise RecordError("invalid_record")
    missing = [field for field in MANIFEST_FIELDS if field not in manifest]
    if missing:
        raise RecordError("missing_manifest_fields")
    if not isinstance(manifest.get("simulated"), bool):
        raise RecordError("invalid_simulated_label")
    if manifest.get("os") != "linux" or manifest.get("architecture") != "x86_64":
        raise RecordError("unsupported_host")
    if not isinstance(manifest.get("revision"), str) or not REV_RE.fullmatch(manifest["revision"]):
        raise RecordError("invalid_revision")
    if not _nonempty(manifest.get("daemon")):
        raise RecordError("empty_daemon")
    if not _nonempty(manifest.get("image_id")):
        raise RecordError("missing_image")
    if manifest.get("account_separation") in (None, "", False):
        raise RecordError("account_separation_missing")
    if manifest.get("account_separation") == manifest.get("container_uid"):
        raise RecordError("uid_is_not_separation")
    if record.get("suite") != "full" or record.get("backend") != manifest.get("backend"):
        raise RecordError("subset_or_backend_mismatch")
    record_image = record.get("image_id")
    limitation = None
    if not _nonempty(record_image):
        limitation = "image_id_unobserved"
    elif record_image != manifest.get("image_id"):
        raise RecordError("changed_image")
    checks = record.get("checks")
    if not isinstance(checks, list):
        raise RecordError("invalid_record")
    if not all(isinstance(row, dict) and isinstance(row.get("name"), str) for row in checks):
        raise RecordError("malformed_stage")
    names = [row.get("name") for row in checks]
    if len(names) != len(set(names)):
        raise RecordError("duplicate_stage")
    if tuple(names) != FULL_STAGES:
        raise RecordError("incomplete_suite")
    if not all(row.get("passed") is True for row in checks):
        raise RecordError("failed_stage")
    # Legacy records may have only a suite ID. Never accept a partial or conflicting set.
    if any("image_id" in row for row in checks):
        for row in checks:
            if not _nonempty(row.get("image_id")):
                limitation = "image_id_unobserved"
            elif row["image_id"] != manifest["image_id"]:
                raise RecordError("changed_image")
    onboarding = checks[0]
    if onboarding.get("cleanup") != "clear":
        raise RecordError("missing_cleanup")
    if record.get("passed") is not True:
        raise RecordError("failed_stage")
    return {
        "qualified": False,
        "schema_ok": True,
        "simulated": manifest.get("simulated") is True,
        "stages": list(FULL_STAGES),
        "reason": limitation or "schema_only",
        "limitation": limitation or "schema_only",
    }


def main(argv=None):
    args = sys.argv[1:] if argv is None else argv
    if len(args) != 2:
        print("usage: check_verification_run.py RECORD MANIFEST", file=sys.stderr)
        return 2
    try:
        report = validate(load(args[0]), load(args[1]))
    except RecordError as exc:
        print(exc.code, file=sys.stderr)
        return 2
    except (OSError, ValueError, TypeError, json.JSONDecodeError):
        print("invalid_record", file=sys.stderr)
        return 2
    print(json.dumps(report, separators=(",", ":")))
    return 0


if __name__ == "__main__":
    sys.exit(main())
