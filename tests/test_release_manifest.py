#!/usr/bin/env python3
import hashlib
import json
import os
import sys
import tempfile
import unittest

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
sys.path.insert(0, os.path.join(ROOT, "scripts"))

import check_release_manifest as checker


def write_fixture(directory, *, revision="abc123", profile="development", architecture="arm64",
                  binary="11" * 32, model="22" * 32, part_bytes=b"part-bytes",
                  part_name="useless-os-arm64.iso.gz.part-00", digest=None, omit_part=False):
    os.makedirs(directory, exist_ok=True)
    part_path = os.path.join(directory, part_name)
    if not omit_part:
        with open(part_path, "wb") as handle:
            handle.write(part_bytes)
        actual = hashlib.sha256(part_bytes).hexdigest()
    else:
        actual = hashlib.sha256(part_bytes).hexdigest()
    manifest = {
        "revision": revision,
        "profile": profile,
        "architecture": architecture,
        "binary_sha256": binary,
        "model_sha256": model,
        "artifact": "useless-os-arm64.iso",
        "artifact_sha256": "33" * 32,
        "parts": [{"name": part_name, "sha256": digest or actual}],
    }
    with open(os.path.join(directory, "useless-os-arm64.iso.manifest.json"), "w", encoding="utf-8") as handle:
        json.dump(manifest, handle)
    return manifest


class ReleaseManifestTests(unittest.TestCase):
    def test_good_fixture_passes(self):
        with tempfile.TemporaryDirectory() as tmp:
            write_fixture(tmp)
            code = checker.main(
                [tmp, "--revision", "abc123", "--profile", "development", "--architecture", "arm64"]
            )
            self.assertEqual(code, 0)

    def test_missing_part_fails(self):
        with tempfile.TemporaryDirectory() as tmp:
            write_fixture(tmp, omit_part=True)
            code = checker.main([tmp, "--revision", "abc123"])
            self.assertEqual(code, 1)

    def test_wrong_revision_fails(self):
        with tempfile.TemporaryDirectory() as tmp:
            write_fixture(tmp, revision="abc123")
            code = checker.main([tmp, "--revision", "fff999"])
            self.assertEqual(code, 1)

    def test_wrong_profile_fails(self):
        with tempfile.TemporaryDirectory() as tmp:
            write_fixture(tmp, profile="development")
            code = checker.main([tmp, "--profile", "bench"])
            self.assertEqual(code, 1)

    def test_mismatched_checksum_fails(self):
        with tempfile.TemporaryDirectory() as tmp:
            write_fixture(tmp, digest="00" * 32)
            code = checker.main([tmp])
            self.assertEqual(code, 1)

    def test_missing_manifest_skips_unless_required(self):
        with tempfile.TemporaryDirectory() as tmp:
            self.assertEqual(checker.main([tmp]), 0)
            self.assertEqual(checker.main([tmp, "--require"]), 1)

    def test_one_core_manifest_fails_full_release_set(self):
        with tempfile.TemporaryDirectory() as tmp:
            write_core_artifact(tmp, architecture="arm64", artifact="useless-os-core-arm64.tar")
            self.assertEqual(
                checker.main([tmp, "--require", "--profile", "core", "--revision", "abc123"]),
                0,
            )
            self.assertEqual(
                checker.main(
                    [tmp, "--release-set", "--profile", "core", "--revision", "abc123"]
                ),
                1,
            )

    def test_complete_release_set_passes(self):
        with tempfile.TemporaryDirectory() as tmp:
            write_complete_release_set(tmp)
            self.assertEqual(
                checker.main(
                    [tmp, "--release-set", "--profile", "core", "--revision", "abc123"]
                ),
                0,
            )

    def test_release_set_rejects_missing_duplicate_and_mixed_fields(self):
        expected = [
            "useless-os-core-arm64.tar",
            "useless-os-core-arm64.iso",
            "useless-os-core-arm64.img",
            "useless-os-core-amd64.tar",
            "useless-os-core-amd64.iso",
            "useless-os-core-amd64.img",
            "useless-os-core-pi-arm64.img",
        ]
        for artifact in expected:
            with tempfile.TemporaryDirectory() as tmp:
                write_complete_release_set(tmp)
                os.remove(os.path.join(tmp, f"{artifact}.manifest.json"))
                self.assertEqual(
                    checker.main(
                        [tmp, "--release-set", "--profile", "core", "--revision", "abc123"]
                    ),
                    1,
                    artifact,
                )
        with tempfile.TemporaryDirectory() as tmp:
            write_complete_release_set(tmp)
            write_core_artifact(
                tmp, architecture="arm64", artifact="useless-os-core-arm64.tar"
            )
            duplicate = os.path.join(tmp, "extra")
            os.makedirs(duplicate)
            write_core_artifact(
                duplicate, architecture="arm64", artifact="useless-os-core-arm64.tar"
            )
            self.assertEqual(
                checker.main(
                    [tmp, "--release-set", "--profile", "core", "--revision", "abc123"]
                ),
                1,
            )
        with tempfile.TemporaryDirectory() as tmp:
            write_complete_release_set(tmp, revision="abc123")
            path = os.path.join(tmp, "useless-os-core-pi-arm64.img.manifest.json")
            with open(path, encoding="utf-8") as handle:
                manifest = json.load(handle)
            manifest["revision"] = "fff999"
            with open(path, "w", encoding="utf-8") as handle:
                json.dump(manifest, handle)
            self.assertEqual(
                checker.main(
                    [tmp, "--release-set", "--profile", "core", "--revision", "abc123"]
                ),
                1,
            )
        with tempfile.TemporaryDirectory() as tmp:
            write_complete_release_set(tmp)
            path = os.path.join(tmp, "useless-os-core-amd64.iso.manifest.json")
            with open(path, encoding="utf-8") as handle:
                manifest = json.load(handle)
            manifest["architecture"] = "arm64"
            with open(path, "w", encoding="utf-8") as handle:
                json.dump(manifest, handle)
            self.assertEqual(
                checker.main(
                    [tmp, "--release-set", "--profile", "core", "--revision", "abc123"]
                ),
                1,
            )
        with tempfile.TemporaryDirectory() as tmp:
            write_complete_release_set(tmp)
            path = os.path.join(tmp, "useless-os-core-arm64.img.manifest.json")
            with open(path, encoding="utf-8") as handle:
                manifest = json.load(handle)
            manifest["model_sha256"] = "22" * 32
            with open(path, "w", encoding="utf-8") as handle:
                json.dump(manifest, handle)
            self.assertEqual(
                checker.main(
                    [tmp, "--release-set", "--profile", "core", "--revision", "abc123"]
                ),
                1,
            )
        with tempfile.TemporaryDirectory() as tmp:
            write_complete_release_set(tmp)
            os.remove(os.path.join(tmp, "useless-os-core-arm64.tar.gz.part-00"))
            self.assertEqual(
                checker.main(
                    [tmp, "--release-set", "--profile", "core", "--revision", "abc123"]
                ),
                1,
            )


def write_core_artifact(directory, *, architecture, artifact, revision="abc123"):
    os.makedirs(directory, exist_ok=True)
    part_name = f"{artifact}.gz.part-00"
    part_bytes = f"{artifact}-bytes".encode("utf-8")
    with open(os.path.join(directory, part_name), "wb") as handle:
        handle.write(part_bytes)
    manifest = {
        "revision": revision,
        "profile": "core",
        "architecture": architecture,
        "binary_sha256": "11" * 32,
        "model_sha256": "none",
        "artifact": artifact,
        "artifact_sha256": "33" * 32,
        "parts": [{"name": part_name, "sha256": hashlib.sha256(part_bytes).hexdigest()}],
    }
    with open(os.path.join(directory, f"{artifact}.manifest.json"), "w", encoding="utf-8") as handle:
        json.dump(manifest, handle)
    return manifest


def write_complete_release_set(directory, revision="abc123"):
    expected = {
        "arm64": [
            "useless-os-core-arm64.tar",
            "useless-os-core-arm64.iso",
            "useless-os-core-arm64.img",
        ],
        "amd64": [
            "useless-os-core-amd64.tar",
            "useless-os-core-amd64.iso",
            "useless-os-core-amd64.img",
        ],
        "pi": ["useless-os-core-pi-arm64.img"],
    }
    for architecture, artifacts in expected.items():
        for artifact in artifacts:
            write_core_artifact(
                directory,
                architecture=architecture,
                artifact=artifact,
                revision=revision,
            )


if __name__ == "__main__":
    unittest.main()
