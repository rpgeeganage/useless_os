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


RELEASE_SET = {
    "arm64": (
        "useless-os-core-arm64.tar",
        "useless-os-core-arm64.iso",
        "useless-os-core-arm64.img",
    ),
    "amd64": (
        "useless-os-core-amd64.tar",
        "useless-os-core-amd64.iso",
        "useless-os-core-amd64.img",
    ),
    "pi": ("useless-os-core-pi-arm64.img",),
}


def check_release_set(manifests: list[str], expected_revision: str | None) -> list[str]:
    errors: list[str] = []
    found: dict[str, dict] = {}
    seen_parts: set[str] = set()
    revisions: set[str] = set()
    for path in manifests:
        try:
            manifest = load_json(path)
        except (OSError, ValueError, json.JSONDecodeError) as err:
            errors.append(f"{path}: {err}")
            continue
        artifact = str(manifest.get("artifact") or "")
        architecture = str(manifest.get("architecture") or "")
        if artifact in found:
            errors.append(f"duplicate artifact {artifact}")
            continue
        found[artifact] = manifest
        if manifest.get("profile") != "core":
            errors.append(f"{artifact}: wrong profile: {manifest.get('profile')!r} != 'core'")
        if manifest.get("model_sha256") != "none":
            errors.append(f"{artifact}: model_sha256 must be none")
        expected_arch = None
        for arch, names in RELEASE_SET.items():
            if artifact in names:
                expected_arch = arch
                break
        if expected_arch is None:
            errors.append(f"unrelated artifact {artifact or path}")
            continue
        if architecture != expected_arch:
            errors.append(
                f"{artifact}: wrong architecture: {architecture!r} != {expected_arch!r}"
            )
        revision = str(manifest.get("revision") or "")
        revisions.add(revision)
        if expected_revision and revision != expected_revision:
            errors.append(f"{artifact}: wrong revision: {revision!r} != {expected_revision!r}")
        part_errors = check_manifest(
            manifest,
            os.path.dirname(path),
            {
                "revision": expected_revision,
                "profile": "core",
                "architecture": expected_arch,
                "model_sha256": "none",
            },
        )
        for error in part_errors:
            errors.append(f"{path}: {error}")
        for part in manifest.get("parts") or []:
            name = part.get("name") if isinstance(part, dict) else None
            if not name:
                continue
            if name in seen_parts:
                errors.append(f"duplicate part {name}")
            seen_parts.add(name)
            if not str(name).startswith(artifact):
                errors.append(f"{artifact}: unrelated part {name}")
    expected_artifacts = [name for names in RELEASE_SET.values() for name in names]
    for artifact in expected_artifacts:
        if artifact not in found:
            errors.append(f"missing artifact {artifact}")
    if len(revisions) > 1:
        errors.append("mixed revisions")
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
    parser.add_argument(
        "--release-set",
        action="store_true",
        help="require the complete Core release set",
    )
    args = parser.parse_args(argv)

    manifests = find_manifests(args.root)
    if not manifests:
        if args.require or args.release_set:
            print("no release manifest found", file=sys.stderr)
            return 1
        print("no release manifest found; skipping")
        return 0
    if args.release_set:
        errors = check_release_set(manifests, args.revision)
        if errors:
            for error in errors:
                print(error, file=sys.stderr)
            return 1
        print("release set: ok")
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
