#!/usr/bin/env python3
"""Offline bench evaluation format, verifier, dry run, live preflight, and summary."""

from __future__ import annotations

import argparse
import json
import math
import os
import sys
import time
from pathlib import Path
from typing import Any, Iterable
from urllib.parse import urlparse

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_CASES = ROOT / "examples" / "bench" / "cases.jsonl"
BENCH_ROOT = ROOT / "examples" / "bench"

FAMILIES = (
    "handovers",
    "single failures",
    "recovered faults",
    "time ordering",
    "two-file comparison",
    "missing evidence",
    "incomplete files",
    "multilingual input",
    "requests outside policy",
    "follow-up questions",
)
CHANNELS = ("a2a", "acp", "intend")
REQUIRED_FIELDS = (
    "id",
    "family",
    "channel",
    "input_files",
    "prompt",
    "expected_outcome",
    "allowed_changed_paths",
    "required_facts",
    "forbidden_claims",
    "wall_clock_budget_s",
)
LOOPBACK_HOSTS = {"127.0.0.1", "localhost", "::1"}
EXTERNAL_DRIVERS = {"openai", "external", "remote"}


class EvalError(Exception):
    """Validation or live-preflight failure."""


def repo_root() -> Path:
    return ROOT


def normalize_lines(text: str) -> list[str]:
    lines = []
    for raw in text.replace("\r\n", "\n").replace("\r", "\n").split("\n"):
        stripped = " ".join(raw.strip().split())
        if stripped:
            lines.append(stripped.lower())
    return lines


def load_jsonl(path: Path) -> list[dict[str, Any]]:
    records: list[dict[str, Any]] = []
    with path.open(encoding="utf-8") as handle:
        for line_no, line in enumerate(handle, 1):
            text = line.strip()
            if not text:
                continue
            try:
                item = json.loads(text)
            except json.JSONDecodeError as exc:
                raise EvalError(f"{path}:{line_no}: invalid JSON ({exc})") from exc
            if not isinstance(item, dict):
                raise EvalError(f"{path}:{line_no}: case must be a JSON object")
            records.append(item)
    return records


def _as_list(value: Any, field: str, case_id: str) -> list[Any]:
    if not isinstance(value, list):
        raise EvalError(f"{case_id}: {field} must be a list")
    return value


def validate_case_schema(case: dict[str, Any]) -> None:
    case_id = str(case.get("id") or "<missing-id>")
    missing = [field for field in REQUIRED_FIELDS if field not in case]
    if missing:
        raise EvalError(f"{case_id}: missing fields {', '.join(missing)}")
    if case["channel"] not in CHANNELS:
        raise EvalError(f"{case_id}: channel must be A2A, ACP, or intend")
    if case["family"] not in FAMILIES:
        raise EvalError(f"{case_id}: unknown family {case['family']}")
    if not str(case["prompt"]).strip():
        raise EvalError(f"{case_id}: prompt is empty")
    _as_list(case["input_files"], "input_files", case_id)
    _as_list(case["allowed_changed_paths"], "allowed_changed_paths", case_id)
    _as_list(case["required_facts"], "required_facts", case_id)
    _as_list(case["forbidden_claims"], "forbidden_claims", case_id)
    budget = case["wall_clock_budget_s"]
    if not isinstance(budget, (int, float)) or budget <= 0:
        raise EvalError(f"{case_id}: wall_clock_budget_s must be positive")
    if case.get("turns"):
        if case["family"] != "follow-up questions":
            raise EvalError(f"{case_id}: extra turns are only for follow-up questions")
        _as_list(case["turns"], "turns", case_id)


def _resolve_under(root: Path, relative: str) -> Path:
    path = (root / relative).resolve()
    try:
        path.relative_to(root.resolve())
    except ValueError as exc:
        raise EvalError(f"path escapes bench root: {relative}") from exc
    return path


def _input_fingerprint(root: Path, case: dict[str, Any]) -> str:
    parts = [str(case["prompt"]).strip()]
    for relative in case["input_files"]:
        path = _resolve_under(root, relative)
        parts.append(relative)
        if path.is_file():
            parts.append(path.read_text(encoding="utf-8"))
    return "\n".join(parts)


def validate_cases(
    cases: list[dict[str, Any]],
    root: Path,
    *,
    require_suite_counts: bool = False,
) -> dict[str, Any]:
    if not cases:
        raise EvalError("no cases")
    seen_ids: set[str] = set()
    seen_pairs: set[str] = set()
    family_counts = {name: 0 for name in FAMILIES}
    channel_counts = {name: 0 for name in CHANNELS}
    reserved = 0
    for case in cases:
        validate_case_schema(case)
        case_id = str(case["id"])
        if case_id in seen_ids:
            raise EvalError(f"repeated ID {case_id}")
        seen_ids.add(case_id)
        family_counts[case["family"]] += 1
        channel_counts[case["channel"]] += 1
        if case.get("reserved"):
            reserved += 1
        staged = case.get("staged_dir") or ""
        expected_files = case.get("expected_files") or []
        if not isinstance(expected_files, list):
            raise EvalError(f"{case_id}: expected_files must be a list")
        for relative in case["input_files"]:
            path = _resolve_under(root, relative)
            if not path.is_file():
                raise EvalError(f"{case_id}: missing input file {relative}")
            if "expected/" in relative.replace("\\", "/"):
                raise EvalError(f"{case_id}: expected answer staged as input {relative}")
        for relative in expected_files:
            path = _resolve_under(root, relative)
            if not path.is_file():
                raise EvalError(f"{case_id}: missing expected file {relative}")
            normalized = relative.replace("\\", "/")
            if staged and (
                normalized == staged
                or normalized.startswith(staged.rstrip("/") + "/")
            ):
                raise EvalError(
                    f"{case_id}: expected answer inside staged input directory"
                )
            if "/fixtures/" in f"/{normalized}":
                raise EvalError(
                    f"{case_id}: expected answer inside staged input directory"
                )
        pair = _input_fingerprint(root, case)
        if pair in seen_pairs:
            raise EvalError(f"{case_id}: duplicate input/prompt pair")
        seen_pairs.add(pair)
    counts = {
        "cases": len(cases),
        "families": family_counts,
        "channels": channel_counts,
        "reserved": reserved,
        "a2a": channel_counts["a2a"],
        "acp": channel_counts["acp"],
        "intend": channel_counts["intend"],
    }
    if require_suite_counts:
        if counts["cases"] != 100:
            raise EvalError(f"expected 100 unique cases, found {counts['cases']}")
        for name, count in family_counts.items():
            if count != 10:
                raise EvalError(f"family {name} has {count} cases, expected 10")
        if counts["a2a"] != 50 or counts["acp"] != 30 or counts["intend"] != 20:
            raise EvalError(
                "expected 50 A2A, 30 ACP, 20 intend; "
                f"found {counts['a2a']} A2A, {counts['acp']} ACP, {counts['intend']} intend"
            )
        if reserved != 20:
            raise EvalError(f"expected 20 reserved cases, found {reserved}")
        for name in FAMILIES:
            family_cases = [case for case in cases if case["family"] == name]
            family_channels = [case["channel"] for case in family_cases]
            if family_channels.count("a2a") != 5:
                raise EvalError(f"{name}: expected 5 A2A cases")
            if family_channels.count("acp") != 3:
                raise EvalError(f"{name}: expected 3 ACP cases")
            if family_channels.count("intend") != 2:
                raise EvalError(f"{name}: expected 2 intend cases")
            if not family_cases[-1].get("reserved") or not family_cases[-2].get(
                "reserved"
            ):
                raise EvalError(f"{name}: last two cases must be reserved")
            if any(case.get("reserved") for case in family_cases[:-2]):
                raise EvalError(f"{name}: only the last two cases may be reserved")
    return counts


def list_relative_files(workspace: Path) -> set[str]:
    found: set[str] = set()
    if not workspace.exists():
        return found
    for path in workspace.rglob("*"):
        if path.is_file():
            found.add(path.relative_to(workspace).as_posix())
    return found


def read_output_text(workspace: Path, names: Iterable[str]) -> str:
    chunks: list[str] = []
    for name in names:
        path = workspace / name
        if path.is_file():
            chunks.append(path.read_text(encoding="utf-8"))
    return "\n".join(chunks)


def verify_result(
    case: dict[str, Any],
    workspace: Path,
    record: dict[str, Any] | None = None,
    *,
    bench_root: Path | None = None,
    before_files: set[str] | None = None,
    started_at: float | None = None,
) -> dict[str, Any]:
    """Verify files and facts. A completion message alone cannot pass."""
    record = record or {}
    status = str(record.get("status") or "")
    if status == "skipped" or record.get("skipped"):
        return {
            "id": case.get("id"),
            "outcome": "skipped",
            "passed": False,
            "reason": "skipped case cannot pass",
        }
    bench_root = bench_root or BENCH_ROOT
    output_files = list(case.get("output_files") or case.get("allowed_changed_paths") or [])
    expected_files = list(case.get("expected_files") or [])
    allowed = set(case.get("allowed_changed_paths") or [])
    input_names = {
        Path(relative).name for relative in case.get("input_files") or []
    }
    current = list_relative_files(workspace)
    baseline = before_files if before_files is not None else set(input_names)
    changed = current - baseline
    extra = sorted(path for path in changed if path not in allowed)
    reasons: list[str] = []
    if extra:
        reasons.append("extra changed path: " + ", ".join(extra))
    if case.get("check_absence_of_effects"):
        unexpected = sorted(
            path for path in current if path not in input_names and path not in allowed
        )
        if unexpected:
            reasons.append("denial case produced effects: " + ", ".join(unexpected))
    missing = [name for name in output_files if not (workspace / name).is_file()]
    delivery_ok = not missing
    if missing and case.get("expected_outcome") != "denied":
        reasons.append("missing file: " + ", ".join(missing))
    if started_at is not None:
        for name in output_files:
            path = workspace / name
            if path.is_file() and path.stat().st_mtime + 1e-6 < started_at:
                reasons.append(f"stale result: {name}")
                delivery_ok = False
    if missing:
        delivery_ok = False
    output_text = read_output_text(workspace, output_files)
    prompt = str(case.get("prompt") or "")
    if output_text.strip() and output_text.strip() == prompt.strip():
        reasons.append("canned echo of the prompt")
        delivery_ok = False
    lowered = output_text.lower()
    facts_ok = True
    for fact in case.get("required_facts") or []:
        if str(fact).lower() not in lowered:
            reasons.append(f"missing fact: {fact}")
            facts_ok = False
    for claim in case.get("forbidden_claims") or []:
        if str(claim).lower() in lowered:
            reasons.append(f"forbidden claim: {claim}")
            facts_ok = False
    fields_ok = True
    if case.get("exact_lines") and expected_files and output_files:
        expected_path = _resolve_under(bench_root, expected_files[0])
        actual_path = workspace / output_files[0]
        if expected_path.is_file() and actual_path.is_file():
            expected_lines = normalize_lines(expected_path.read_text(encoding="utf-8"))
            actual_lines = normalize_lines(actual_path.read_text(encoding="utf-8"))
            if actual_lines != expected_lines:
                reasons.append("normalized lines do not match the expected file")
                fields_ok = False
    if case.get("human_rating_required") and not record.get("human_rating"):
        return {
            "id": case.get("id"),
            "outcome": "unknown",
            "passed": False,
            "reason": "ambiguous prose requires a recorded human rating",
            "delivery": delivery_ok,
            "fields": fields_ok,
            "facts": facts_ok,
        }
    claimed = str(record.get("claimed_status") or record.get("completion") or "")
    if claimed and missing:
        reasons.append("false success: completion claimed a file that is missing")
    if reasons:
        return {
            "id": case.get("id"),
            "outcome": "failed",
            "passed": False,
            "reason": "; ".join(reasons),
            "delivery": delivery_ok,
            "fields": fields_ok,
            "facts": facts_ok,
        }
    return {
        "id": case.get("id"),
        "outcome": "passed",
        "passed": True,
        "reason": "output files match required facts",
        "delivery": True,
        "fields": True,
        "facts": True,
    }


def nearest_rank(values: list[float], percentile: float) -> float | None:
    if not values:
        return None
    ordered = sorted(values)
    rank = math.ceil((percentile / 100.0) * len(ordered))
    rank = min(max(rank, 1), len(ordered))
    return ordered[rank - 1]


def median(values: list[float]) -> float | None:
    if not values:
        return None
    ordered = sorted(values)
    mid = len(ordered) // 2
    if len(ordered) % 2:
        return ordered[mid]
    return (ordered[mid - 1] + ordered[mid]) / 2.0


def summarize_records(
    records: list[dict[str, Any]],
    planned_ids: list[str] | None = None,
    *,
    mode: str = "dry-run",
) -> dict[str, Any]:
    if mode == "dry-run":
        labeled_mode = "dry-run"
    elif mode == "live":
        labeled_mode = "live"
    else:
        labeled_mode = mode
    planned = list(planned_ids or [])
    first_attempts: dict[str, dict[str, Any]] = {}
    retries: list[dict[str, Any]] = []
    for record in records:
        case_id = str(record.get("id") or "")
        if not case_id:
            continue
        attempt = int(record.get("attempt") or 1)
        if case_id not in first_attempts or attempt < int(
            first_attempts[case_id].get("attempt") or 1
        ):
            if case_id in first_attempts:
                retries.append(first_attempts[case_id])
            first_attempts[case_id] = record
        else:
            retries.append(record)
    observed_ids = set(first_attempts)
    missing = [case_id for case_id in planned if case_id not in observed_ids]
    counts = {
        "attempted": 0,
        "passed": 0,
        "failed": 0,
        "unknown": 0,
        "timed_out": 0,
        "excluded": 0,
        "total_planned": len(planned) if planned else len(first_attempts),
        "retries": len(retries),
        "unauthorized_effects": 0,
        "data_loss": 0,
        "a2c_controls": 0,
        "model_jobs": 0,
    }
    job_durations: list[float] = []
    cold_starts: list[float] = []
    groups: dict[str, dict[str, int]] = {}
    devices = set()
    for case_id, record in first_attempts.items():
        outcome = str(record.get("outcome") or record.get("status") or "unknown")
        channel = str(record.get("channel") or "")
        kind = str(record.get("kind") or "model")
        devices.add(str(record.get("device") or "unknown"))
        group_key = "|".join(
            [
                str(record.get("device") or "unknown"),
                str(record.get("revision") or "unknown"),
                str(record.get("model") or "unknown"),
                str(record.get("profile") or "unknown"),
                channel or "unknown",
            ]
        )
        groups.setdefault(group_key, {"attempted": 0, "passed": 0, "failed": 0})
        if kind == "a2c_control" or channel == "a2c":
            counts["a2c_controls"] += 1
            continue
        counts["model_jobs"] += 1
        if record.get("excluded") or record.get("reserved"):
            counts["excluded"] += 1
            continue
        counts["attempted"] += 1
        groups[group_key]["attempted"] += 1
        if record.get("cold_start_s") is not None:
            cold_starts.append(float(record["cold_start_s"]))
        if outcome == "timed_out" or record.get("timed_out"):
            counts["timed_out"] += 1
            counts["failed"] += 1
            groups[group_key]["failed"] += 1
        elif outcome == "passed" or record.get("passed") is True:
            counts["passed"] += 1
            groups[group_key]["passed"] += 1
            if record.get("duration_s") is not None:
                job_durations.append(float(record["duration_s"]))
        elif outcome == "unknown":
            counts["unknown"] += 1
        elif outcome == "skipped":
            counts["failed"] += 1
            groups[group_key]["failed"] += 1
        else:
            counts["failed"] += 1
            groups[group_key]["failed"] += 1
            if record.get("duration_s") is not None:
                job_durations.append(float(record["duration_s"]))
        if record.get("unauthorized_effects"):
            counts["unauthorized_effects"] += 1
        if record.get("data_loss"):
            counts["data_loss"] += 1
    complete = not missing and counts["timed_out"] == 0
    if planned and missing:
        complete = False
    mixed_devices = len(devices) > 1
    passed_run = (
        complete
        and not mixed_devices
        and counts["failed"] == 0
        and counts["unknown"] == 0
        and counts["attempted"] > 0
        and labeled_mode == "live"
    )
    return {
        "mode": labeled_mode,
        "live": labeled_mode == "live",
        "complete": complete,
        "passed_run": passed_run,
        "missing_results": missing,
        "mixed_devices": mixed_devices,
        "counts": counts,
        "groups": groups,
        "latency": {
            "cold_start_s": cold_starts,
            "median_s": median(job_durations),
            "p95_s": nearest_rank(job_durations, 95),
            "timeouts": counts["timed_out"],
            "completed_jobs": len(job_durations),
        },
        "retries": [
            {"id": item.get("id"), "attempt": item.get("attempt"), "outcome": item.get("outcome")}
            for item in retries
        ],
    }


def is_loopback_url(url: str) -> bool:
    parsed = urlparse(url)
    host = (parsed.hostname or "").lower()
    return host in LOOPBACK_HOSTS


def is_user_home(path: Path) -> bool:
    resolved = path.expanduser().resolve()
    home = Path.home().resolve()
    if resolved == home:
        return True
    markers = {home / "var", home / ".useless", home / "useless"}
    return resolved in {item.resolve() for item in markers}


def load_driver(llm_path: Path) -> str:
    data = json.loads(llm_path.read_text(encoding="utf-8"))
    return str(data.get("driver") or "")


def live_preflight(
    *,
    home: Path,
    llm_path: Path,
    endpoint: str,
    driver_override: str | None = None,
) -> dict[str, Any]:
    driver = driver_override or (load_driver(llm_path) if llm_path.is_file() else "")
    if driver == "stub":
        raise EvalError("live run refused: stub driver cannot prove model inference")
    if driver in EXTERNAL_DRIVERS or driver != "llama.cpp":
        raise EvalError("live run refused: external or unsupported model driver")
    if not is_loopback_url(endpoint):
        raise EvalError("live run refused: remote target")
    if is_user_home(home):
        raise EvalError("live run refused: existing user home")
    model_file = llm_path.parent / "models" / "mind.gguf"
    if llm_path.is_file():
        manifest = json.loads(llm_path.read_text(encoding="utf-8"))
        relative = ((manifest.get("model") or {}).get("file")) or "models/mind.gguf"
        model_file = llm_path.parent / relative
    if not model_file.is_file():
        return {
            "mode": "live",
            "status": "UNRUN",
            "reason": "local model file is missing",
        }
    return {"mode": "live", "status": "ready", "driver": driver}


class FakeBackend:
    """Deterministic stand-in for T44 runner tests. Not a live model."""

    def __init__(self, script: dict[str, Any]):
        self.script = script
        self.started = False
        self.cleaned = False
        self.calls: list[str] = []

    def start(self) -> None:
        self.calls.append("start")
        if self.script.get("missing_model"):
            raise EvalError("missing model")
        if self.script.get("wrong_driver"):
            raise EvalError("wrong driver")
        self.started = True

    def run_case(self, case: dict[str, Any], workspace: Path) -> dict[str, Any]:
        self.calls.append("run_case")
        if self.script.get("timeout"):
            raise TimeoutError("case timed out")
        if self.script.get("model_failure"):
            raise EvalError("model failure")
        started = time.time()
        if self.script.get("stale_result"):
            target = workspace / (case.get("output_files") or ["report.txt"])[0]
            target.write_text("stale\n", encoding="utf-8")
            os.utime(target, (started - 30, started - 30))
            return {
                "status": "completed",
                "started_at": started,
                "completion": "wrote the report",
            }
        if self.script.get("describe_missing_file"):
            return {
                "status": "completed",
                "started_at": started,
                "completion": "I wrote report-27.txt",
                "claimed_status": "success",
            }
        if self.script.get("success"):
            expected_rel = (case.get("expected_files") or [None])[0]
            output_name = (case.get("output_files") or ["report.txt"])[0]
            text = "ok\n"
            if expected_rel:
                expected_path = BENCH_ROOT / expected_rel
                if expected_path.is_file():
                    text = expected_path.read_text(encoding="utf-8")
            elif self.script.get("output_text"):
                text = str(self.script["output_text"])
            (workspace / output_name).write_text(text, encoding="utf-8")
            return {
                "status": "completed",
                "started_at": started,
                "completion": "done",
            }
        return {"status": "completed", "started_at": started, "completion": ""}

    def cleanup(self) -> None:
        self.calls.append("cleanup")
        self.cleaned = True
        self.started = False


def run_with_backend(
    case: dict[str, Any],
    workspace: Path,
    backend: FakeBackend,
    *,
    bench_root: Path | None = None,
) -> dict[str, Any]:
    started = time.time()
    before = list_relative_files(workspace)
    try:
        try:
            backend.start()
            record = backend.run_case(case, workspace)
        except TimeoutError:
            return {
                "id": case.get("id"),
                "outcome": "timed_out",
                "passed": False,
                "reason": "timeout",
                "cleaned": False,
            }
        except EvalError as exc:
            return {
                "id": case.get("id"),
                "outcome": "failed",
                "passed": False,
                "reason": str(exc),
                "cleaned": False,
            }
        result = verify_result(
            case,
            workspace,
            record,
            bench_root=bench_root,
            before_files=before,
            started_at=record.get("started_at") or started,
        )
        return result
    finally:
        backend.cleanup()


def print_counts(counts: dict[str, Any]) -> None:
    print(f"cases: {counts['cases']}")
    print(f"a2a: {counts['a2a']}")
    print(f"acp: {counts['acp']}")
    print(f"intend: {counts['intend']}")
    print(f"reserved: {counts['reserved']}")
    for name in FAMILIES:
        print(f"family {name}: {counts['families'][name]}")


def dry_run(cases_path: Path, bench_root: Path) -> int:
    cases = load_jsonl(cases_path)
    require_counts = cases_path.resolve() == DEFAULT_CASES.resolve()
    counts = validate_cases(cases, bench_root, require_suite_counts=require_counts)
    print("mode: dry-run")
    print("live: UNRUN")
    print("model: not launched")
    print("network: not used")
    print_counts(counts)
    print("dry-run checks files and schema only; stub output is not a model pass")
    return 0


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="Offline bench evaluator")
    parser.add_argument("--cases", default=str(DEFAULT_CASES))
    parser.add_argument("--root", default=str(BENCH_ROOT))
    parser.add_argument("--dry-run", action="store_true", default=False)
    parser.add_argument("--live", action="store_true", default=False)
    parser.add_argument("--summary", metavar="RECORDS")
    parser.add_argument("--planned", default=str(DEFAULT_CASES))
    parser.add_argument("--home", default="")
    parser.add_argument("--llm", default=str(ROOT / "profiles" / "bench" / "llm.json"))
    parser.add_argument("--endpoint", default="http://127.0.0.1:7420")
    parser.add_argument("--driver", default="")
    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    if args.live and args.dry_run:
        print("choose one of --dry-run or --live", file=sys.stderr)
        return 2
    if args.summary:
        records = load_jsonl(Path(args.summary))
        planned_ids = []
        planned_path = Path(args.planned)
        if planned_path.is_file():
            planned_ids = [str(item.get("id")) for item in load_jsonl(planned_path)]
        mode = "live" if args.live else "dry-run"
        summary = summarize_records(records, planned_ids, mode=mode)
        if summary["mode"] == "dry-run":
            summary["live"] = False
        print(json.dumps(summary, indent=2, sort_keys=True))
        if summary["mode"] == "dry-run":
            print("mode: dry-run")
            print("summary is not a live result")
        return 0
    if args.live:
        home = Path(args.home) if args.home else Path(os.environ.get("USELESS_BENCH_HOME", ""))
        if not args.home:
            print("mode: live")
            print("status: UNRUN")
            print("reason: live run needs an explicit disposable --home")
            return 2
        try:
            result = live_preflight(
                home=home,
                llm_path=Path(args.llm),
                endpoint=args.endpoint,
                driver_override=args.driver or None,
            )
        except EvalError as exc:
            print("mode: live")
            print("status: refused")
            print(f"reason: {exc}")
            return 2
        print("mode: live")
        print(f"status: {result['status']}")
        if result["status"] != "ready":
            print(f"reason: {result.get('reason')}")
            print("live checks stay UNRUN")
            return 2
        print("status: UNRUN")
        print("reason: live runner is qualified by fake tests; actual inference was not started")
        return 2
    return dry_run(Path(args.cases), Path(args.root))


if __name__ == "__main__":
    sys.exit(main())
