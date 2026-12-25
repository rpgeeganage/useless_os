"""Combine the two released Core manifests without rebuilding or moving their tags."""

import base64
import hashlib
import json
import os
import re
from urllib.error import HTTPError
from urllib.parse import urlencode
from urllib.request import Request, urlopen

INDEX = "application/vnd.oci.image.index.v1+json"
MANIFESTS = ("application/vnd.oci.image.manifest.v1+json",
             "application/vnd.docker.distribution.manifest.v2+json")
ACCEPT = ", ".join((*MANIFESTS, INDEX, "application/vnd.docker.distribution.manifest.list.v2+json"))
DESCRIPTION = (
    "An agent-native Debian computer for your hardware. Your agent can use the setup skill "
    "to request its own workspace. You approve access and choose its tools. "
    "Core runs on Linux x86-64 and ARM64 without bundled model weights. "
    "Experimental. Non-commercial use only."
)


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def registry(repo):
    # Use the repository workflow identity. Never forward its credentials to blob storage.
    credentials = os.environ["GITHUB_ACTOR"] + ":" + os.environ["GH_TOKEN"]
    query = urlencode({"service": "ghcr.io", "scope": f"repository:{repo}:pull,push"})
    auth = Request("https://ghcr.io/token?" + query)
    auth.add_unredirected_header("Authorization", "Basic " + base64.b64encode(credentials.encode()).decode())
    with urlopen(auth, timeout=30) as response:
        token = json.load(response)["token"]

    def request(path, data=None):
        req = Request(f"https://ghcr.io/v2/{repo}/{path}", data=data,
                      method="GET" if data is None else "PUT", headers={"Accept": ACCEPT})
        req.add_unredirected_header("Authorization", "Bearer " + token)
        if data is not None:
            req.add_header("Content-Type", INDEX)
        with urlopen(req, timeout=40) as response:
            return response.read()

    return request


def descriptor(request, revision, architecture):
    tag = f"core-{revision}-{architecture}"
    raw = request("manifests/" + tag)
    manifest = json.loads(raw)
    if manifest.get("mediaType") not in MANIFESTS:
        raise ValueError(f"Expected one image manifest for {tag}")
    config_digest = manifest["config"]["digest"]
    if not re.fullmatch(r"sha256:[0-9a-f]{64}", config_digest):
        raise ValueError("Invalid config digest")
    config = request("blobs/" + config_digest)
    if digest(config) != config_digest:
        raise ValueError(f"Config digest mismatch for {tag}")
    image = json.loads(config)
    labels = image["config"]["Labels"]
    if (image["os"] != "linux" or image["architecture"] != architecture
            or labels.get("org.opencontainers.image.revision") != revision
            or labels.get("useless.model") != "none"
            or labels.get("useless.profile") != "development"):
        raise ValueError(f"Unexpected image or profile for {tag}")
    print(f"Verified {tag} {digest(raw)}")
    return {"mediaType": manifest["mediaType"], "digest": digest(raw), "size": len(raw),
            "platform": {"os": "linux", "architecture": architecture}}


def publish(request, repo, tag, revision):
    source = "https://github.com/" + repo
    metadata = {
        "title": "Useless OS Core", "description": DESCRIPTION,
        "source": source, "url": "https://useless-os.github.io/",
        "documentation": f"{source}/blob/{tag}/docs/DOCKER.md#build-core",
        "version": tag, "revision": revision,
    }
    index = {
        "schemaVersion": 2, "mediaType": INDEX,
        "manifests": [descriptor(request, revision, arch) for arch in ("amd64", "arm64")],
        "annotations": {"org.opencontainers.image." + k: v for k, v in metadata.items()},
    }
    data = json.dumps(index, sort_keys=True, separators=(",", ":")).encode()
    # A published release tag is immutable. Only the latest alias may advance.
    try:
        existing = request("manifests/" + tag)
    except HTTPError as exc:
        if exc.code != 404:
            raise
        existing = None
    if existing is not None and existing != data:
        raise ValueError(f"Refusing to replace existing {tag}")
    for name in (tag, "latest"):
        path = "manifests/" + name
        if name != tag or existing is None:
            request(path, data)
        if request(path) != data:
            raise ValueError(f"Registry readback mismatch for {name}")
        print(f"Verified ghcr.io/{repo}:{name} at {digest(data)}")


if __name__ == "__main__":
    repository = os.environ["GITHUB_REPOSITORY"].lower()
    publish(registry(repository), repository, os.environ["RELEASE_TAG"], os.environ["RELEASE_REVISION"])
