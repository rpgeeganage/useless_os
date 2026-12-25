"""Exercise the container index publication rules against an in-memory registry."""

import json
import unittest
from urllib.error import HTTPError

from scripts import publish_core_index as core


class TestCoreIndex(unittest.TestCase):
    def setUp(self):
        self.store = {}
        self.writes = []
        self.revision = "a" * 40
        self.image("amd64")
        self.image("arm64")

    def image(self, arch, revision=None, model="none"):
        config = json.dumps({
            "os": "linux", "architecture": arch,
            "config": {"Labels": {
                "org.opencontainers.image.revision": revision or self.revision,
                "useless.model": model, "useless.profile": "development",
            }},
        }).encode()
        digest = core.digest(config)
        self.store["blobs/" + digest] = config
        self.store[f"manifests/core-{self.revision}-{arch}"] = json.dumps({
            "mediaType": core.MANIFESTS[0], "config": {"digest": digest},
        }).encode()

    def request(self, path, data=None):
        if data is not None:
            self.writes.append(path)
            self.store[path] = data
        if path not in self.store:
            raise HTTPError(path, 404, "missing", {}, None)
        return self.store[path]

    def publish(self):
        core.publish(self.request, "owner/project", "v1.2.3", self.revision)

    def test_version_and_latest_resolve_to_the_same_annotated_images(self):
        self.publish()
        self.assertEqual(self.writes, ["manifests/v1.2.3", "manifests/latest"])
        self.assertEqual(self.store["manifests/latest"], self.store["manifests/v1.2.3"])
        index = json.loads(self.store["manifests/latest"])
        self.assertEqual(index["annotations"]["org.opencontainers.image.revision"], self.revision)
        self.assertEqual([m["platform"]["architecture"] for m in index["manifests"]], ["amd64", "arm64"])
        self.writes.clear()
        self.publish()
        self.assertEqual(self.writes, ["manifests/latest"])

    def test_rejects_incorrect_release_inputs_before_any_write(self):
        for revision, model in [("b" * 40, "none"), (self.revision, "unwanted")]:
            self.image("arm64", revision, model)
            with self.assertRaises(ValueError):
                self.publish()
            self.assertEqual(self.writes, [])

    def test_does_not_replace_existing_release(self):
        self.store["manifests/v1.2.3"] = b"other"
        with self.assertRaises(ValueError):
            self.publish()
        self.assertEqual(self.writes, [])
