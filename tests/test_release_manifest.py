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


if __name__ == "__main__":
    unittest.main()
