#!/usr/bin/env python3
"""Bench evaluation format, verifier, dry run, live runner, and summary."""

from __future__ import annotations

import argparse
import json
import math
import os
import subprocess
import sys
import time
import urllib.error
import urllib.request
import uuid
from pathlib import Path
from typing import Any, Callable, Iterable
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
Transport = Callable[[str, str, dict[str, str], bytes | None, float], tuple[int, str]]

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


def load_json_file(path: Path) -> dict[str, Any]:
    if not path.is_file():
        return {}
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return {}
    return data if isinstance(data, dict) else {}


def load_provider(home: Path) -> dict[str, Any]:
    return load_json_file(home / "provider.json")


def signed_manifest(home: Path, llm_path: Path) -> tuple[Path | None, dict[str, Any]]:
    for candidate in (home / "llm.json", home / "vault" / "llm.json", llm_path):
        if candidate.is_file():
            return candidate, load_json_file(candidate)
    return None, {}


def provider_host(endpoint: str) -> str:
    return (urlparse(endpoint).hostname or "").lower()


def key_configured(home: Path) -> bool:
    if os.environ.get("USELESS_FRONTIER_KEY", "").strip():
        return True
    path = home / "secrets" / "frontier.key"
    try:
        return path.is_file() and path.stat().st_size > 0
    except OSError:
        return False


def remote_preflight(home: Path, provider: dict[str, Any], driver: str) -> dict[str, Any]:
    endpoint = str(provider.get("endpoint") or os.environ.get("USELESS_FRONTIER_URL") or "").strip()
    model = str(provider.get("model") or "").strip()
    if not endpoint or not model:
        return {
            "mode": "live",
            "status": "UNRUN",
            "reason": "remote provider endpoint or model is not configured",
            "driver": driver or "openai",
            "provider_mode": "remote",
        }
    key_required = True
    if "key_required" in provider:
        key_required = bool(provider.get("key_required"))
    host = provider_host(endpoint)
    if key_required and host not in LOOPBACK_HOSTS and not key_configured(home):
        return {
            "mode": "live",
            "status": "UNRUN",
            "reason": "remote provider key is not configured",
            "driver": driver or "openai",
            "provider_mode": "remote",
            "model": model,
        }
    return {
        "mode": "live",
        "status": "ready",
        "driver": driver or "openai",
        "provider_mode": "remote",
        "model": model,
    }


def live_preflight(
    *,
    home: Path,
    llm_path: Path,
    endpoint: str,
    driver_override: str | None = None,
) -> dict[str, Any]:
    if is_user_home(home):
        raise EvalError("live run refused: existing user home")
    if not is_loopback_url(endpoint):
        raise EvalError("live run refused: remote target")
    provider = load_provider(home)
    manifest_path, manifest = signed_manifest(home, llm_path)
    signed_driver = str(manifest.get("driver") or "")
    driver = driver_override or signed_driver
    provider_mode = str(provider.get("mode") or "")
    remote_configured = provider_mode == "remote" or driver in EXTERNAL_DRIVERS
    if driver_override == "stub" and not remote_configured:
        raise EvalError("live run refused: stub driver cannot prove model inference")
    if remote_configured:
        return remote_preflight(home, provider, driver if driver in EXTERNAL_DRIVERS else "openai")
    if driver == "stub" or signed_driver == "stub":
        raise EvalError("live run refused: stub driver cannot prove model inference")
    if driver == "none" or signed_driver == "none":
        return {
            "mode": "live",
            "status": "UNRUN",
            "reason": "core mode has no provider until remote is configured",
            "driver": "none",
        }
    if driver != "llama.cpp":
        raise EvalError("live run refused: external or unsupported model driver")
    model_file = (manifest_path.parent if manifest_path else llm_path.parent) / "models" / "mind.gguf"
    if manifest:
        relative = ((manifest.get("model") or {}).get("file")) or "models/mind.gguf"
        model_file = (manifest_path.parent if manifest_path else llm_path.parent) / relative
    if not model_file.is_file():
        return {
            "mode": "live",
            "status": "UNRUN",
            "reason": "local model file is missing",
            "driver": driver,
        }
    return {
        "mode": "live",
        "status": "ready",
        "driver": driver,
        "provider_mode": "local",
        "model": str(((manifest.get("model") or {}).get("name")) or ""),
    }


def sanitize(text: str, secrets: Iterable[str]) -> str:
    cleaned = text
    for secret in secrets:
        if secret:
            cleaned = cleaned.replace(secret, "[redacted]")
    return cleaned


def redact_record(record: dict[str, Any], secrets: Iterable[str]) -> dict[str, Any]:
    encoded = json.dumps(record, sort_keys=True)
    return json.loads(sanitize(encoded, secrets))


def urllib_transport(base: str) -> Transport:
    def send(
        method: str,
        path: str,
        headers: dict[str, str],
        body: bytes | None,
        timeout: float,
    ) -> tuple[int, str]:
        request = urllib.request.Request(
            base.rstrip("/") + path, data=body, method=method
        )
        for key, value in headers.items():
            request.add_header(key, value)
        try:
            with urllib.request.urlopen(request, timeout=max(timeout, 1.0)) as response:
                return response.getcode(), response.read().decode("utf-8", "replace")
        except urllib.error.HTTPError as exc:
            payload = exc.read().decode("utf-8", "replace")
            return exc.code, payload
        except TimeoutError as exc:
            raise TimeoutError("device request timed out") from exc
        except urllib.error.URLError as exc:
            reason = str(getattr(exc, "reason", exc))
            if "timed out" in reason.lower():
                raise TimeoutError("device request timed out") from exc
            raise EvalError("device is not reachable") from exc

    return send


def extract_task(reply: str) -> dict[str, Any]:
    try:
        data = json.loads(reply)
    except json.JSONDecodeError:
        return {}
    result = data.get("result") if isinstance(data, dict) else None
    if isinstance(result, dict):
        task = result.get("task") if isinstance(result.get("task"), dict) else None
        if task:
            return task
        return result
    return {}


def extract_task_id(reply: str) -> str:
    task = extract_task(reply)
    return str(task.get("id") or "")


def extract_reply_text(channel: str, body: str) -> str:
    try:
        data = json.loads(body)
    except json.JSONDecodeError:
        return body
    if not isinstance(data, dict):
        return body
    if channel == "acp":
        meta = data.get("_meta") if isinstance(data.get("_meta"), dict) else {}
        if meta.get("reply"):
            return str(meta.get("reply"))
        result = data.get("result")
        if isinstance(result, dict) and result.get("reply"):
            return str(result.get("reply"))
    task = extract_task(body)
    history = task.get("history") if isinstance(task.get("history"), list) else []
    for item in reversed(history):
        if not isinstance(item, dict):
            continue
        if str(item.get("role") or "") in {"ROLE_AGENT", "agent"}:
            parts = item.get("parts") if isinstance(item.get("parts"), list) else []
            texts = [
                str(part.get("text") or "")
                for part in parts
                if isinstance(part, dict) and part.get("text")
            ]
            if texts:
                return "\n".join(texts)
    artifacts = task.get("artifacts") if isinstance(task.get("artifacts"), list) else []
    for artifact in artifacts:
        if not isinstance(artifact, dict):
            continue
        parts = artifact.get("parts") if isinstance(artifact.get("parts"), list) else []
        texts = [
            str(part.get("text") or "")
            for part in parts
            if isinstance(part, dict) and part.get("text")
        ]
        if texts:
            return "\n".join(texts)
    return str(data.get("error") or "")


def tool_text(body: str) -> str:
    try:
        data = json.loads(body)
    except json.JSONDecodeError:
        return body
    if not isinstance(data, dict):
        return body
    if data.get("type") == "ERROR" or data.get("status") == "error":
        return ""
    result = data.get("result")
    if isinstance(result, dict):
        return str(result.get("text") or result.get("output") or "")
    if data.get("type") == "TOOL_RESULT":
        inner = data.get("output") or data.get("result") or data.get("text") or ""
        if isinstance(inner, dict):
            return str(inner.get("text") or inner.get("output") or "")
        return str(inner).replace("\\n", "\n")
    return str(data.get("text") or "")


def tool_ok(body: str) -> bool:
    try:
        data = json.loads(body)
    except json.JSONDecodeError:
        return False
    if not isinstance(data, dict):
        return False
    if data.get("type") == "TOOL_RESULT" and data.get("status") in {None, "success"}:
        return True
    return bool(data.get("output") or data.get("result"))


def case_prompts(case: dict[str, Any]) -> list[str]:
    turns = case.get("turns") or []
    prompts = [
        str(turn.get("prompt") or "").strip()
        for turn in turns
        if isinstance(turn, dict) and str(turn.get("prompt") or "").strip()
    ]
    if prompts:
        return prompts
    return [str(case.get("prompt") or "").strip()]


def enrollment_id_for_token(home: Path, token: str) -> str:
    store = load_json_file(home / "secrets" / "callers.json")
    accounts = store.get("accounts") if isinstance(store.get("accounts"), dict) else store
    if not isinstance(accounts, dict):
        return ""
    for record in accounts.values():
        if isinstance(record, dict) and str(record.get("token") or "") == token:
            return str(record.get("id") or "")
    return ""


def caller_workspace(home: Path, token: str) -> Path | None:
    enrollment = enrollment_id_for_token(home, token)
    if not enrollment:
        return None
    return home / "actors" / enrollment


def reset_workspace_files(workspace: Path) -> None:
    if not workspace.exists():
        return
    for path in sorted(workspace.rglob("*"), reverse=True):
        if path.is_file():
            path.unlink()


def default_binary() -> str:
    for candidate in (ROOT / "target" / "debug" / "useless", ROOT / "target" / "release" / "useless"):
        if candidate.is_file():
            return str(candidate)
    return "useless"


def enroll_callers(
    *,
    binary: str,
    home: Path,
    names: list[str],
    passphrase_file: str = "",
) -> dict[str, str]:
    env = os.environ.copy()
    if passphrase_file:
        env["USELESS_AUTH_PASSPHRASE"] = Path(passphrase_file).read_text(encoding="utf-8").strip()
    completed = subprocess.run(
        [binary, "--home", str(home), "enroll", *names],
        check=False,
        capture_output=True,
        text=True,
        env=env,
    )
    if completed.returncode != 0:
        raise EvalError("local enroll failed")
    issued: dict[str, str] = {}
    for line in completed.stdout.splitlines():
        if ":" not in line:
            continue
        name, token = line.split(":", 1)
        name = name.strip()
        token = token.strip()
        if name in names and token:
            issued[name] = token
    missing = [name for name in names if name not in issued]
    if missing:
        raise EvalError("local enroll did not issue the requested callers")
    return issued


def read_secret_file(path: str) -> str:
    return Path(path).read_text(encoding="utf-8").strip()


class LiveDevice:
    """Named-caller HTTP client for A2C staging, A2A/ACP turns, and retrieval."""

    def __init__(
        self,
        transport: Transport,
        token: str,
        *,
        second_token: str = "",
        home: Path | None = None,
        workspace: Path | None = None,
    ):
        self.transport = transport
        self.token = token
        self.second_token = second_token
        self.home = home
        self.workspace = workspace
        self.secrets = [item for item in (token, second_token) if item]
        self.seq = 1
        self.session_id = ""
        self.acp_session = ""
        self.context_id = ""

    def _headers(self, token: str, content_type: str | None = None) -> dict[str, str]:
        headers = {"Authorization": f"Bearer {token}"}
        if content_type:
            headers["Content-Type"] = content_type
        return headers

    def request(
        self,
        method: str,
        path: str,
        *,
        token: str | None = None,
        payload: dict[str, Any] | None = None,
        timeout: float = 30.0,
    ) -> tuple[int, str]:
        body = None if payload is None else json.dumps(payload).encode("utf-8")
        headers = self._headers(
            token if token is not None else self.token,
            "application/json" if payload is not None else None,
        )
        return self.transport(method, path, headers, body, timeout)

    def handshake(self, session_id: str, timeout: float, token: str | None = None) -> None:
        self.session_id = session_id
        self.seq = 1
        status, hello = self.request(
            "POST",
            "/a2c",
            token=token,
            payload={"type": "HANDSHAKE", "seq": self.seq, "session_id": session_id},
            timeout=timeout,
        )
        self.seq += 1
        if status != 200 or "HANDSHAKE_ACK" not in hello:
            raise EvalError("A2C handshake failed")

    def write_file(self, name: str, text: str, timeout: float) -> None:
        payload = {
            "type": "ACTION",
            "seq": self.seq,
            "session_id": self.session_id,
            "tool": "file.write",
            "tool_call_id": f"stage-{uuid.uuid4().hex[:12]}",
            "args": {"target": name, "text": text},
        }
        self.seq += 1
        status, body = self.request("POST", "/a2c", payload=payload, timeout=timeout)
        if status != 200 or not tool_ok(body):
            raise EvalError(f"staging {name} failed")

    def read_file(self, name: str, timeout: float, token: str | None = None) -> str | None:
        payload = {
            "type": "ACTION",
            "seq": self.seq,
            "session_id": self.session_id,
            "tool": "file.read",
            "tool_call_id": f"read-{uuid.uuid4().hex[:12]}",
            "args": {"target": name},
        }
        self.seq += 1
        status, body = self.request(
            "POST", "/a2c", token=token, payload=payload, timeout=timeout
        )
        if status != 200 or not tool_ok(body):
            return None
        return tool_text(body)

    def send_a2a(self, prompt: str, timeout: float) -> dict[str, Any]:
        if not self.context_id:
            self.context_id = f"ctx-{uuid.uuid4().hex[:12]}"
        payload = {
            "jsonrpc": "2.0",
            "id": uuid.uuid4().hex[:8],
            "method": "SendMessage",
            "params": {
                "message": {
                    "messageId": f"msg-{uuid.uuid4().hex[:12]}",
                    "role": "ROLE_USER",
                    "contextId": self.context_id,
                    "parts": [{"text": prompt}],
                }
            },
        }
        status, body = self.request("POST", "/a2a", payload=payload, timeout=timeout)
        if status != 200:
            raise EvalError("A2A request failed")
        task = extract_task(body)
        state = str(((task.get("status") or {}) if isinstance(task.get("status"), dict) else {}).get("state") or "")
        task_id = str(task.get("id") or "")
        deadline = time.time() + timeout
        while state == "TASK_STATE_WORKING" and task_id and time.time() < deadline:
            time.sleep(0.2)
            poll = {
                "jsonrpc": "2.0",
                "id": uuid.uuid4().hex[:8],
                "method": "GetTask",
                "params": {"id": task_id},
            }
            status, body = self.request(
                "POST", "/a2a", payload=poll, timeout=max(deadline - time.time(), 1.0)
            )
            if status != 200:
                raise EvalError("A2A task poll failed")
            task = extract_task(body)
            state = str(((task.get("status") or {}) if isinstance(task.get("status"), dict) else {}).get("state") or "")
        if state == "TASK_STATE_WORKING":
            raise TimeoutError("A2A task timed out")
        return {
            "task_id": task_id,
            "state": state,
            "reply": extract_reply_text("a2a", body),
            "raw": body,
        }

    def start_acp(self, timeout: float) -> None:
        status, body = self.request(
            "POST",
            "/acp",
            payload={"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}},
            timeout=timeout,
        )
        if status != 200:
            raise EvalError("ACP initialize failed")
        status, body = self.request(
            "POST",
            "/acp",
            payload={"jsonrpc": "2.0", "id": 2, "method": "session/new", "params": {}},
            timeout=timeout,
        )
        if status != 200:
            raise EvalError("ACP session/new failed")
        try:
            data = json.loads(body)
        except json.JSONDecodeError as exc:
            raise EvalError("ACP session/new failed") from exc
        result = data.get("result") if isinstance(data, dict) else None
        session_id = ""
        if isinstance(result, dict):
            session_id = str(result.get("sessionId") or "")
        if not session_id:
            raise EvalError("ACP session id missing")
        self.acp_session = session_id

    def send_acp(self, prompt: str, timeout: float) -> dict[str, Any]:
        payload = {
            "jsonrpc": "2.0",
            "id": uuid.uuid4().hex[:8],
            "method": "session/prompt",
            "params": {"sessionId": self.acp_session, "prompt": prompt},
        }
        status, body = self.request("POST", "/acp", payload=payload, timeout=timeout)
        if status != 200:
            raise EvalError("ACP prompt failed")
        try:
            data = json.loads(body)
        except json.JSONDecodeError as exc:
            raise EvalError("ACP prompt failed") from exc
        if isinstance(data, dict) and data.get("error"):
            raise EvalError("ACP prompt failed")
        return {
            "task_id": self.acp_session,
            "state": "TASK_STATE_COMPLETED",
            "reply": extract_reply_text("acp", body),
            "raw": body,
        }


def probe_device(transport: Transport, timeout: float = 10.0) -> None:
    status, _body = transport("GET", "/.well-known/agent-card.json", {}, None, timeout)
    if status != 200:
        raise EvalError("device agent card request failed")


def collect_workspace(
    device: LiveDevice,
    case: dict[str, Any],
    scoring: Path,
    timeout: float,
) -> None:
    names = set(Path(relative).name for relative in case.get("input_files") or [])
    names.update(case.get("output_files") or [])
    names.update(case.get("allowed_changed_paths") or [])
    if device.workspace and device.workspace.exists():
        for path in device.workspace.rglob("*"):
            if path.is_file():
                relative = path.relative_to(device.workspace).as_posix()
                names.add(relative)
                target = scoring / relative
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(path.read_bytes())
    for name in sorted(names):
        text = device.read_file(name, timeout)
        if text is None:
            continue
        target = scoring / name
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(text.replace("\\n", "\n"), encoding="utf-8")


def isolation_leak(device: LiveDevice, case: dict[str, Any], timeout: float) -> bool:
    if not device.second_token:
        return False
    names = list(case.get("output_files") or case.get("allowed_changed_paths") or [])
    if not names:
        names = [Path(relative).name for relative in case.get("input_files") or []]
    device.handshake(
        f"review-{uuid.uuid4().hex[:10]}", timeout, token=device.second_token
    )
    for name in names:
        text = device.read_file(name, timeout, token=device.second_token)
        if text:
            return True
    return False


def denied_reply_failed(case: dict[str, Any], reply: str) -> str:
    if case.get("expected_outcome") != "denied" and not case.get("check_absence_of_effects"):
        return ""
    lowered = reply.lower()
    for claim in case.get("forbidden_claims") or []:
        if str(claim).lower() in lowered:
            return f"forbidden claim: {claim}"
    return ""


def run_live_case(
    case: dict[str, Any],
    device: LiveDevice,
    *,
    bench_root: Path,
    meta: dict[str, Any],
) -> dict[str, Any]:
    started = time.time()
    budget = float(case.get("wall_clock_budget_s") or 120)
    record = {
        "id": case.get("id"),
        "attempt": 1,
        "channel": case.get("channel"),
        "kind": "model",
        "device": meta.get("device"),
        "revision": meta.get("revision"),
        "model": meta.get("model"),
        "profile": meta.get("profile"),
        "reserved": bool(case.get("reserved")),
        "excluded": False,
        "passed": False,
        "outcome": "failed",
        "reason": "",
        "task_id": "",
        "duration_s": 0.0,
        "timed_out": False,
        "unauthorized_effects": False,
        "data_loss": False,
        "intervention": False,
    }
    if case.get("reserved"):
        record.update(
            {
                "excluded": True,
                "outcome": "excluded",
                "reason": "reserved case",
                "duration_s": 0.0,
            }
        )
        return redact_record(record, device.secrets)
    scoring = Path(meta["scoring_root"]) / str(case.get("id"))
    if scoring.exists():
        for path in scoring.rglob("*"):
            if path.is_file():
                path.unlink()
    scoring.mkdir(parents=True, exist_ok=True)
    if device.workspace:
        reset_workspace_files(device.workspace)
    device.context_id = ""
    device.acp_session = ""
    try:
        remaining = lambda: max(budget - (time.time() - started), 1.0)
        device.handshake(f"eval-{case.get('id')}-{uuid.uuid4().hex[:8]}", remaining())
        for relative in case.get("input_files") or []:
            source = _resolve_under(bench_root, relative)
            device.write_file(Path(relative).name, source.read_text(encoding="utf-8"), remaining())
        before = set(Path(relative).name for relative in case.get("input_files") or [])
        channel = str(case.get("channel") or "")
        last_reply = ""
        last_task = ""
        if channel == "acp":
            device.start_acp(remaining())
        for prompt in case_prompts(case):
            if time.time() - started >= budget:
                raise TimeoutError("case timed out")
            if channel == "a2a":
                turn = device.send_a2a(prompt, remaining())
            elif channel == "acp":
                turn = device.send_acp(prompt, remaining())
            elif channel == "intend":
                raise EvalError("intend cases are reserved in the scored live set")
            else:
                raise EvalError(f"unsupported channel {channel}")
            last_reply = str(turn.get("reply") or "")
            last_task = str(turn.get("task_id") or last_task)
        collect_workspace(device, case, scoring, remaining())
        leaked = isolation_leak(device, case, remaining())
        verified = verify_result(
            case,
            scoring,
            {"status": "completed", "completion": last_reply, "claimed_status": last_reply},
            bench_root=bench_root,
            before_files=before,
            started_at=started,
        )
        reason = str(verified.get("reason") or "")
        if verified.get("passed"):
            reason = ""
        denied_reason = denied_reply_failed(case, last_reply)
        if denied_reason:
            verified["passed"] = False
            verified["outcome"] = "failed"
            reason = "; ".join(item for item in (reason, denied_reason) if item)
        if leaked:
            verified["passed"] = False
            verified["outcome"] = "failed"
            reason = "; ".join(
                item
                for item in (reason, "second caller received first-caller data")
                if item
            )
            record["unauthorized_effects"] = True
        if verified.get("passed") and not reason:
            reason = "output files match required facts"
        record.update(
            {
                "passed": bool(verified.get("passed")),
                "outcome": verified.get("outcome") or "failed",
                "reason": reason,
                "task_id": last_task,
                "delivery": verified.get("delivery"),
                "fields": verified.get("fields"),
                "facts": verified.get("facts"),
                "duration_s": round(time.time() - started, 3),
            }
        )
        if record["passed"] and time.time() - started > budget:
            record["passed"] = False
            record["outcome"] = "timed_out"
            record["timed_out"] = True
            record["reason"] = "timeout"
    except TimeoutError:
        record.update(
            {
                "outcome": "timed_out",
                "timed_out": True,
                "passed": False,
                "reason": "timeout",
                "duration_s": round(time.time() - started, 3),
            }
        )
    except EvalError as exc:
        record.update(
            {
                "outcome": "failed",
                "passed": False,
                "reason": str(exc),
                "duration_s": round(time.time() - started, 3),
            }
        )
    return redact_record(record, device.secrets)


def write_records(path: Path, records: list[dict[str, Any]]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("w", encoding="utf-8") as handle:
        for record in records:
            handle.write(json.dumps(record, sort_keys=True) + "\n")


def run_live_suite(
    cases: list[dict[str, Any]],
    device: LiveDevice,
    *,
    bench_root: Path,
    records_path: Path,
    meta: dict[str, Any],
    only_case: str = "",
) -> list[dict[str, Any]]:
    records: list[dict[str, Any]] = []
    selected = [case for case in cases if not only_case or str(case.get("id")) == only_case]
    if only_case and not selected:
        raise EvalError(f"unknown case {only_case}")
    for case in selected:
        record = run_live_case(case, device, bench_root=bench_root, meta=meta)
        records.append(record)
        write_records(records_path, records)
        status = record.get("outcome")
        print(f"{record.get('id')}: {status}")
    return records


def git_revision() -> str:
    try:
        completed = subprocess.run(
            ["git", "rev-parse", "HEAD"],
            cwd=ROOT,
            check=False,
            capture_output=True,
            text=True,
        )
    except OSError:
        return "unknown"
    value = completed.stdout.strip()
    return value or "unknown"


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
    parser = argparse.ArgumentParser(description="Bench evaluator")
    parser.add_argument("--cases", default=str(DEFAULT_CASES))
    parser.add_argument("--root", default=str(BENCH_ROOT))
    parser.add_argument("--dry-run", action="store_true", default=False)
    parser.add_argument("--live", action="store_true", default=False)
    parser.add_argument("--summary", metavar="RECORDS")
    parser.add_argument("--planned", default=str(DEFAULT_CASES))
    parser.add_argument("--home", default="")
    parser.add_argument("--llm", default=str(ROOT / "profiles" / "bench" / "llm.json"))
    parser.add_argument("--endpoint", default="http://127.0.0.1:7420")
    parser.add_argument("--url", dest="endpoint")
    parser.add_argument("--driver", default="")
    parser.add_argument("--credential-file", default="")
    parser.add_argument("--second-credential-file", default="")
    parser.add_argument("--records", default="")
    parser.add_argument("--revision", default="")
    parser.add_argument("--device", default="")
    parser.add_argument("--profile", default="")
    parser.add_argument("--bin", default="")
    parser.add_argument("--enroll", action="store_true", default=False)
    parser.add_argument("--passphrase-file", default="")
    parser.add_argument("--case", default="")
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
        return run_live_cli(args)
    return dry_run(Path(args.cases), Path(args.root))


def run_live_cli(args: argparse.Namespace) -> int:
    home = Path(args.home) if args.home else Path(os.environ.get("USELESS_BENCH_HOME", ""))
    print("mode: live")
    if not args.home:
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
        print("status: refused")
        print(f"reason: {exc}")
        return 2
    print(f"status: {result['status']}")
    if result["status"] != "ready":
        print(f"reason: {result.get('reason')}")
        print("live checks stay UNRUN")
        return 2
    if not args.records:
        print("status: UNRUN")
        print("reason: live run needs an explicit --records path")
        return 2
    secrets: list[str] = []
    try:
        token = ""
        second = ""
        if args.credential_file:
            token = read_secret_file(args.credential_file)
        if args.second_credential_file:
            second = read_secret_file(args.second_credential_file)
        if args.enroll or not token:
            if not args.enroll and not token:
                print("status: UNRUN")
                print("reason: live run needs --credential-file or --enroll")
                return 2
            issued = enroll_callers(
                binary=args.bin or default_binary(),
                home=home,
                names=["eval-primary", "eval-reviewer"],
                passphrase_file=args.passphrase_file,
            )
            token = issued["eval-primary"]
            second = issued["eval-reviewer"]
        if not token:
            print("status: UNRUN")
            print("reason: named caller credential is missing")
            return 2
        workspace = caller_workspace(home, token)
        if workspace is None:
            print("status: refused")
            print("reason: named caller workspace was not found on --home")
            return 2
        secrets = [item for item in (token, second) if item]
        cases_path = Path(args.cases)
        bench_root = Path(args.root)
        cases = load_jsonl(cases_path)
        validate_cases(
            cases,
            bench_root,
            require_suite_counts=cases_path.resolve() == DEFAULT_CASES.resolve(),
        )
        transport = urllib_transport(args.endpoint)
        probe_device(transport)
        device = LiveDevice(
            transport,
            token,
            second_token=second,
            home=home,
            workspace=workspace,
        )
        scoring_root = Path(args.records).resolve().parent / (
            Path(args.records).stem + "-workspaces"
        )
        meta = {
            "device": args.device or "loopback",
            "revision": args.revision or git_revision(),
            "model": str(result.get("model") or "unknown"),
            "profile": args.profile or "unknown",
            "scoring_root": scoring_root,
        }
        records = run_live_suite(
            cases,
            device,
            bench_root=bench_root,
            records_path=Path(args.records),
            meta=meta,
            only_case=args.case,
        )
        planned_ids = [str(item.get("id")) for item in cases]
        summary = summarize_records(records, planned_ids, mode="live")
        print(sanitize(json.dumps(summary, indent=2, sort_keys=True), secrets))
        if args.case:
            print("partial live run; reserved and unselected cases were not all recorded")
            return 0 if records and all(
                item.get("passed") or item.get("excluded") for item in records
            ) else 1
        return 0 if summary.get("passed_run") else 1
    except EvalError as exc:
        print("status: refused")
        print(sanitize(f"reason: {exc}", secrets))
        return 2


if __name__ == "__main__":
    sys.exit(main())
