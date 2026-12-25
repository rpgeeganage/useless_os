"""Verify and assemble one public Core artifact offline, without loading it."""

import argparse
import gzip
import hashlib
import json
import os
from pathlib import Path
import re
import sys
import tempfile
import zlib

from check_release_manifest import RELEASE_SET

ARCH = {name: arch for arch, names in RELEASE_SET.items() for name in names}
BLOCK = 1024 * 1024
MAX_BYTES = 16 * 1024**3


def sha(value):
    return isinstance(value, str) and re.fullmatch("[0-9a-f]{64}", value)


def copy_checked(source, target, expected, remaining):
    digest = hashlib.sha256()
    size = 0
    while chunk := source.read(BLOCK):
        size += len(chunk)
        if size > remaining:
            raise ValueError("Core artifact exceeds size limit")
        digest.update(chunk)
        target.write(chunk)
    if not size or digest.hexdigest() != expected:
        raise ValueError("empty file or SHA-256 mismatch")
    return size


def assemble(directory, artifact, revision, manifest_sha256):
    if artifact not in ARCH or not re.fullmatch("[0-9a-f]{40}", revision) or not sha(manifest_sha256):
        raise ValueError("expected a Core filename, full Git revision and manifest SHA-256")
    if directory.is_symlink() or not directory.is_dir():
        raise ValueError("expected a private download directory")
    manifest = directory / (artifact + ".manifest.json")
    if manifest.is_symlink() or not manifest.is_file() or manifest.stat().st_size > BLOCK:
        raise ValueError("invalid manifest file")
    data = manifest.read_bytes()
    if hashlib.sha256(data).hexdigest() != manifest_sha256:
        raise ValueError("manifest SHA-256 mismatch")
    meta = json.loads(data)
    expected = dict(artifact=artifact, revision=revision, architecture=ARCH[artifact],
                    profile="core", model_sha256="none")
    if not isinstance(meta, dict) or any(meta.get(k) != v for k, v in expected.items()):
        raise ValueError("wrong artifact, revision, architecture, profile or model")
    if not sha(meta.get("artifact_sha256")) or not sha(meta.get("binary_sha256")):
        raise ValueError("invalid artifact or binary digest")
    parts = meta.get("parts")
    if not isinstance(parts, list) or not 1 <= len(parts) <= 100:
        raise ValueError("invalid part count")
    # Derive every filename locally, even when the manifest digest matches.
    names = [f"{artifact}.gz.part-{n:02d}" for n in range(len(parts))]
    for name, part in zip(names, parts):
        if not isinstance(part, dict) or part.get("name") != name or not sha(part.get("sha256")):
            raise ValueError("invalid or out-of-order part")
    if {file.name for file in directory.iterdir()} != {manifest.name, *names}:
        raise ValueError("expected only the manifest and its parts in a fresh directory")

    output = directory / artifact
    with tempfile.TemporaryFile(dir=directory) as compressed:
        remaining = MAX_BYTES
        for name, part in zip(names, parts):
            path = directory / name
            if path.is_symlink() or not path.is_file():
                raise ValueError("expected a regular part file")
            with path.open("rb") as source:
                remaining -= copy_checked(source, compressed, part["sha256"], remaining)
        compressed.seek(0)
        with tempfile.NamedTemporaryFile(dir=directory) as staged:
            with gzip.GzipFile(fileobj=compressed, mode="rb") as source:
                size = copy_checked(source, staged, meta["artifact_sha256"], MAX_BYTES)
            staged.flush()
            # Publish only a verified file, and never replace an existing name.
            os.link(staged.name, output)
    return {"file": str(output), "bytes": size, "sha256": meta["artifact_sha256"],
            "architecture": ARCH[artifact], "revision": revision}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--artifact", required=True, choices=sorted(ARCH))
    parser.add_argument("--revision", required=True)
    parser.add_argument("--manifest-sha256", required=True, help="trusted digest without sha256: prefix")
    args = parser.parse_args()
    try:
        print(json.dumps(assemble(**vars(args))))
    except (OSError, ValueError, EOFError, zlib.error) as error:
        print(f"assembly failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
