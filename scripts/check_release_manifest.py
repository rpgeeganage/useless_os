#!/usr/bin/env python3
"""Offline validator for packed release manifests and split parts."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import sys


REQUIRED = (
    "revision",
    "profile",
    "architecture",
    "binary_sha256",
    "model_sha256",
    "artifact",
    "artifact_sha256",
    "parts",
)


def sha256_file(path: str) -> str:
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def load_json(path: str) -> dict:
    with open(path, encoding="utf-8") as handle:
        payload = json.load(handle)
    if not isinstance(payload, dict):
        raise ValueError(f"{path} is not a JSON object")
    return payload


def check_manifest(manifest: dict, root: str, expected: dict) -> list[str]:
    errors = []
    for key in REQUIRED:
        if key not in manifest or manifest[key] in ("", None, []):
            errors.append(f"missing {key}")
    if errors:
        return errors

    for key in ("revision", "profile", "architecture"):
        want = expected.get(key)
        if want and manifest.get(key) != want:
            errors.append(f"wrong {key}: {manifest.get(key)!r} != {want!r}")

    for key in ("binary_sha256", "model_sha256", "artifact_sha256"):
        want = expected.get(key)
        if want and manifest.get(key) != want:
            errors.append(f"mismatched checksum for {key}")

    parts = manifest.get("parts")
    if not isinstance(parts, list) or not parts:
        errors.append("missing part")
        return errors

    for part in parts:
        name = part.get("name") if isinstance(part, dict) else None
        digest = part.get("sha256") if isinstance(part, dict) else None
        if not name or not digest:
            errors.append("missing part")
            continue
        path = os.path.join(root, name)
        if not os.path.isfile(path):
            errors.append(f"missing part {name}")
            continue
        actual = sha256_file(path)
        if actual != digest:
            errors.append(f"mismatched checksum for {name}")
    return errors


def find_manifests(root: str) -> list[str]:
    found = []
    for dirpath, _, filenames in os.walk(root):
        for name in filenames:
            if name.endswith(".manifest.json") or name == "manifest.json":
                found.append(os.path.join(dirpath, name))
    return sorted(found)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", help="directory that holds manifests and parts")
    parser.add_argument("--revision")
    parser.add_argument("--profile")
    parser.add_argument("--architecture")
    parser.add_argument("--binary-sha256")
    parser.add_argument("--model-sha256")
    parser.add_argument("--artifact-sha256")
    parser.add_argument(
        "--require",
        action="store_true",
        help="fail when no manifest is present",
    )
    args = parser.parse_args(argv)

    manifests = find_manifests(args.root)
    if not manifests:
        if args.require:
            print("no release manifest found", file=sys.stderr)
            return 1
        print("no release manifest found; skipping")
        return 0

    expected = {
        "revision": args.revision,
        "profile": args.profile,
        "architecture": args.architecture,
        "binary_sha256": args.binary_sha256,
        "model_sha256": args.model_sha256,
        "artifact_sha256": args.artifact_sha256,
    }
    failed = False
    for path in manifests:
        try:
            manifest = load_json(path)
        except (OSError, ValueError, json.JSONDecodeError) as err:
            print(f"{path}: {err}", file=sys.stderr)
            failed = True
            continue
        errors = check_manifest(manifest, os.path.dirname(path), expected)
        if errors:
            failed = True
            for error in errors:
                print(f"{path}: {error}", file=sys.stderr)
        else:
            print(f"{path}: ok")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
