#!/usr/bin/env python3
"""Blind a synthetic trial roster and freeze private cases."""
import argparse
import hashlib
import json
import os
import re
import sys

MAX_LINE_BYTES = 64 * 1024
MAX_LINES = 1000
MAX_TICKET = 4096
MAX_PAIR_BYTES = 1024
MAX_PAIRS = 12
ID_RE = re.compile(r"[a-z0-9-]{1,48}\Z")
REV_RE = re.compile(r"[0-9a-f]{40}\Z")
ROSTER_FIELDS = ("id", "repo", "base", "head", "ticket")
CASE_FIELDS = ("id", "status", "seconds", "pairs")
PAIR_FIELDS = ("input", "expect")


class TrialError(Exception):
    def __init__(self, code, line):
        self.code = code
        self.line = line
        super().__init__(f"{code} line {line}")


class _DuplicateKey(Exception):
    pass


def _reject_constant(_value):
    raise ValueError("nonfinite")


def _object(pairs):
    keys = [key for key, _value in pairs]
    if len(keys) != len(set(keys)):
        raise _DuplicateKey
    return dict(pairs)


def _line_bytes(line):
    return len(line.encode("utf-8"))


def _parse_object(raw, line):
    try:
        value = json.loads(raw, object_pairs_hook=_object, parse_constant=_reject_constant)
    except _DuplicateKey:
        raise TrialError("duplicate_key", line) from None
    except (ValueError, json.JSONDecodeError, TypeError):
        raise TrialError("invalid_json", line) from None
    if not isinstance(value, dict):
        raise TrialError("invalid_json", line)
    return value


def _iter_objects(stream):
    for index, raw in enumerate(stream, start=1):
        if index > MAX_LINES:
            raise TrialError("too_many_lines", index)
        line = raw[:-1] if raw.endswith("\n") else raw
        if line.endswith("\r"):
            line = line[:-1]
        if _line_bytes(line) > MAX_LINE_BYTES:
            raise TrialError("line_too_long", index)
        if not line:
            raise TrialError("invalid_json", index)
        yield index, _parse_object(line, index)


def _require_fields(item, fields, line):
    extra = set(item) - set(fields)
    missing = set(fields) - set(item)
    if extra:
        raise TrialError("extra_field", line)
    if missing:
        raise TrialError("missing_field", line)


def _has_nul(value):
    if isinstance(value, str):
        return "\0" in value
    if isinstance(value, list):
        return any(_has_nul(item) for item in value)
    if isinstance(value, dict):
        return any(_has_nul(key) or _has_nul(item) for key, item in value.items())
    return False


def read_roster(stream):
    rows = []
    seen_ids = set()
    seen_pairs = set()
    for index, item in _iter_objects(stream):
        _require_fields(item, ROSTER_FIELDS, index)
        ident, repo, base, head, ticket = (item[name] for name in ROSTER_FIELDS)
        if _has_nul(item):
            raise TrialError("nul", index)
        if not isinstance(ident, str) or not ID_RE.fullmatch(ident):
            raise TrialError("invalid_id", index)
        if not isinstance(repo, str) or not ID_RE.fullmatch(repo):
            raise TrialError("invalid_repo", index)
        if not isinstance(base, str) or not REV_RE.fullmatch(base):
            raise TrialError("invalid_revision", index)
        if not isinstance(head, str) or not REV_RE.fullmatch(head):
            raise TrialError("invalid_revision", index)
        if base == head:
            raise TrialError("identical_revisions", index)
        if not isinstance(ticket, str) or not ticket.strip():
            raise TrialError("empty_ticket", index)
        if len(ticket) > MAX_TICKET:
            raise TrialError("invalid_ticket", index)
        if ident in seen_ids:
            raise TrialError("duplicate_id", index)
        pair = (repo, base, head)
        if pair in seen_pairs:
            raise TrialError("duplicate_pair", index)
        seen_ids.add(ident)
        seen_pairs.add(pair)
        rows.append({"id": ident, "repo": repo, "base": base, "head": head, "ticket": ticket})
    return rows


def _pair(item, line):
    if not isinstance(item, dict):
        raise TrialError("invalid_pair", line)
    _require_fields(item, PAIR_FIELDS, line)
    raw_in, expect = item["input"], item["expect"]
    if not isinstance(raw_in, str) or not isinstance(expect, str):
        raise TrialError("invalid_pair", line)
    if "\0" in raw_in or "\0" in expect:
        raise TrialError("nul", line)
    if _line_bytes(raw_in) > MAX_PAIR_BYTES or _line_bytes(expect) > MAX_PAIR_BYTES:
        raise TrialError("oversize_pair", line)
    if expect.endswith("\n") or expect.endswith("\r"):
        raise TrialError("trailing_expect", line)
    return {"input": raw_in, "expect": expect}


def read_cases(stream, roster):
    known = {row["id"] for row in roster}
    rows = []
    seen = set()
    for index, item in _iter_objects(stream):
        _require_fields(item, CASE_FIELDS, index)
        if _has_nul(item):
            raise TrialError("nul", index)
        ident, status, seconds, pairs = (item[name] for name in CASE_FIELDS)
        if not isinstance(ident, str) or not ID_RE.fullmatch(ident):
            raise TrialError("invalid_id", index)
        if ident not in known:
            raise TrialError("unknown_id", index)
        if ident in seen:
            raise TrialError("duplicate_id", index)
        if status not in ("ready", "cannot_author"):
            raise TrialError("invalid_status", index)
        if isinstance(seconds, bool) or not isinstance(seconds, int) or seconds < 0:
            raise TrialError("invalid_seconds", index)
        if not isinstance(pairs, list):
            raise TrialError("invalid_pairs", index)
        if status == "cannot_author":
            if pairs:
                raise TrialError("invalid_pairs", index)
            checked = []
        else:
            if not 1 <= len(pairs) <= MAX_PAIRS:
                raise TrialError("invalid_pairs", index)
            checked = [_pair(pair, index) for pair in pairs]
        seen.add(ident)
        rows.append({"id": ident, "status": status, "seconds": seconds, "pairs": checked})
    if seen != known:
        raise TrialError("missing_case", 0)
    return rows


def freeze(cases):
    ordered = sorted(cases, key=lambda row: row["id"])
    payload = json.dumps(ordered, sort_keys=True, separators=(",", ":"), ensure_ascii=False)
    return hashlib.sha256(payload.encode("utf-8")).hexdigest()


def freeze_report(cases):
    return {
        "digest": freeze(cases),
        "rows": len(cases),
        "ready": sum(1 for row in cases if row["status"] == "ready"),
        "cannot_author": sum(1 for row in cases if row["status"] == "cannot_author"),
        "seconds": sum(row["seconds"] for row in cases),
    }


def blind_rows(rows):
    return [{"id": row["id"], "ticket": row["ticket"]} for row in rows]


def _open_text(path):
    try:
        return open(path, encoding="utf-8")
    except (OSError, UnicodeError):
        raise TrialError("unreadable", 0) from None


def _write_freeze(path, digest):
    flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL
    try:
        fd = os.open(path, flags, 0o600)
    except OSError:
        raise TrialError("unwritable", 0) from None
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as stream:
            stream.write(digest + "\n")
    except OSError:
        raise TrialError("unwritable", 0) from None


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    blind = sub.add_parser("blind")
    blind.add_argument("roster")
    frozen = sub.add_parser("freeze")
    frozen.add_argument("roster")
    frozen.add_argument("cases")
    frozen.add_argument("--out", required=True)
    args = parser.parse_args(argv)
    try:
        if args.command == "blind":
            with _open_text(args.roster) as stream:
                rows = read_roster(stream)
            for row in blind_rows(rows):
                print(json.dumps(row, separators=(",", ":"), ensure_ascii=False))
            return 0
        with _open_text(args.roster) as stream:
            roster = read_roster(stream)
        with _open_text(args.cases) as stream:
            cases = read_cases(stream, roster)
        report = freeze_report(cases)
        _write_freeze(args.out, report["digest"])
        print(json.dumps(report, separators=(",", ":"), sort_keys=True))
        return 0
    except TrialError as exc:
        print(str(exc), file=sys.stderr)
        return 2
    except UnicodeError:
        print("unreadable line 0", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
