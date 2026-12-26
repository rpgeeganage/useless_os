"""Sandbox-only evidence. Read project metadata as data without importing project code."""
import hashlib
import json
from pathlib import Path
import re
import sys


def digest(path):
    if not path.is_file() or path.is_symlink() or any(parent.is_symlink() for parent in path.parents):
        raise ValueError("expected a regular file")
    with path.open("rb") as stream:
        h = hashlib.sha256()
        for chunk in iter(lambda: stream.read(65536), b""):
            h.update(chunk)
    return h.hexdigest()


def dependencies(path):
    text = path.read_text(encoding="utf8")
    if path.name == "Cargo.lock":
        import tomllib
        for pkg in tomllib.loads(text)["package"]:
            if "source" in pkg:
                yield pkg["name"], pkg["version"]
    elif path.name == "package-lock.json":
        for name, entry in json.loads(text)["packages"].items():
            if name:
                yield entry.get("name", name.split("node_modules/")[-1]), entry["version"]
    elif path.name == "go.mod":
        block = False
        for line in text.splitlines():
            line = line.split("//")[0].strip()
            if line == "require (":
                block = True
            elif line == ")":
                block = False
            elif line and (line.startswith("require ") or block):
                name, version = line.removeprefix("require ").split()
                yield name, version
            elif line.startswith(("replace ", "exclude ")):
                yield None, None
    else:
        for line in text.splitlines():
            line = line.split("#")[0].strip()
            if line:
                match = re.fullmatch(r"([\w.-]+)==([\w.+-]+)", line)
                yield match.groups() if match else (None, None)


def scan():
    packages, sources, partial = [], {}, False
    for name in ("requirements.txt", "Cargo.lock", "package-lock.json", "go.mod"):
        path = Path(name)
        if not path.is_file():
            continue
        sources[name] = digest(path)
        if path.stat().st_size > 1024 * 1024:
            partial = True
            continue
        try:
            for pkg, version in dependencies(path):
                if len(packages) >= 96:
                    partial = True
                    break
                if not (isinstance(pkg, str) and re.fullmatch(r"[@\w./+-]{1,120}", pkg, re.ASCII)
                        and isinstance(version, str) and re.fullmatch(r"[\w.+~-]{1,64}", version, re.ASCII)):
                    partial = True
                    continue
                packages.append([pkg, version, name])
        except (ImportError, KeyError, TypeError, ValueError, AttributeError, RecursionError):
            partial = True
    return {"packages": sorted(packages), "sources": sources, "partial": partial or not sources}


if __name__ == "__main__":
    output = sys.argv[1]
    if output:
        print(json.dumps({"name": output, "sha256": digest(Path(output))}))
    else:
        print(json.dumps(scan()))
