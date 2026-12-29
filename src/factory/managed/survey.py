"""Inspect a fresh managed workspace without importing or executing its project."""
import hashlib
import importlib.metadata
import json
from pathlib import Path
import re
import shutil
import sys
import tarfile
import zipfile


def normalize(name):
    return re.sub("[-_.]+", "-", name).lower()


def pins(root):
    path = root / "requirements.txt"
    if not path.exists():
        return [], []
    if path.stat().st_size > 65536:
        return [], ["requirements_too_large"]
    result, gaps = {}, []
    for line in path.read_text(encoding="utf8").splitlines():
        line = line.partition("#")[0].strip()
        if not line:
            continue
        match = re.fullmatch(r"([a-zA-Z0-9][a-zA-Z0-9._-]{0,99})==([a-zA-Z0-9][a-zA-Z0-9.+_-]{0,63})", line)
        if not match or len(result) >= 32:
            gaps.append("unsupported_requirement")
            break
        name, version = match.groups()
        name = normalize(name)
        if name in result and result[name] != version:
            gaps.append("conflicting_versions")
            break
        result[name] = version
    return sorted(result.items()), gaps


def unpack(root, data, pin):
    # Reviewed pure Python wheels only. No setup hooks, links or overwrites.
    from email.parser import BytesParser
    import io
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        entries = archive.infolist()
        if len(entries) > 1500 or sum(f.file_size for f in entries) > 12 * 1024 * 1024:
            raise ValueError("wheel_size_limit")
        info, = [f for f in entries if re.fullmatch(r"[^/]+\.dist-info/METADATA", f.filename)]
        meta = BytesParser().parsebytes(archive.read(info))
        if normalize(meta["Name"]) + "==" + meta["Version"] != pin:
            raise ValueError("wheel_identity_mismatch")
        tags = archive.read(info.filename.removesuffix("METADATA") + "WHEEL").decode()
        if "Tag: py3-none-any" not in tags.splitlines() or "Root-Is-Purelib: true" not in tags.splitlines():
            raise ValueError("unsupported_wheel")
        if meta.get_all("Requires-Dist"):
            raise ValueError("transitive_dependencies_require_image")
        for entry in entries:
            path = entry.filename.rstrip("/").split("/")
            if (any(p in ("", ".", "..") or "\\" in p for p in path)
                    or path[0].endswith(".data") or entry.filename.endswith((".pth", ".so"))
                    or (entry.external_attr >> 16) & 0o170000 == 0o120000):
                raise ValueError("unsupported_wheel_entry")
            if entry.is_dir():
                continue
            dest = root.joinpath(*path)
            dest.parent.mkdir(parents=True, exist_ok=True)
            with dest.open("xb") as output:
                output.write(archive.read(entry))


def resolve(root, cache, restore):
    requirements, gaps = pins(root)
    dependencies = []
    for name, version in requirements:
        pin = name + "==" + version
        try:
            present = importlib.metadata.version(name) == version
        except importlib.metadata.PackageNotFoundError:
            present = False
        if pin in cache:
            digest = cache[pin]
            if restore:
                data = Path("/tmp/uos-" + digest + ".whl").read_bytes()
                if hashlib.sha256(data).hexdigest() != digest:
                    raise ValueError("wheel_digest_mismatch")
                unpack(root, data, pin)
            state = "restored" if restore else "cached"
        elif present:
            state = "installed"
        else:
            state = "missing"
            gaps.append("missing_dependency")
        dependencies.append({"pin": pin, "state": state})
    return dependencies, sorted(set(gaps))


CONTRACTS = {
    "python": (["worker.py"], ["python3"], "worker.py", "unittest"),
    "node": (["worker.js", "test_worker.js"], ["node"], "worker.js", "node --test"),
    "rust": (["Cargo.toml", "Cargo.lock"], ["cargo", "rustc", "cc"], "src/main.rs", "cargo test --frozen"),
    "go": (["go.mod"], ["go"], "main.go", "go test"),
    "make": (["Makefile"], ["make"], "worker", "make test"),
}


MANIFESTS = {"node":"package-lock.json", "go":"go.mod", "rust":"Cargo.lock", "make":"Makefile"}


def pack_key(root, builder):
    manifest = root / MANIFESTS[builder]
    if manifest.is_file() and manifest.stat().st_size <= 2**20:
        return builder + ":" + hashlib.sha256(manifest.read_bytes()).hexdigest()


def restore_pack(root, builder, key, digest, source=None):
    if key != pack_key(root, builder):
        raise ValueError("manifest_changed")
    source = source or Path("/tmp/uos-" + digest + ".tar.gz")
    if hashlib.sha256(source.read_bytes()).hexdigest() != digest:
        raise ValueError("pack_digest_mismatch")
    dest = root / ("node_modules" if builder == "node" else "vendor")
    dest.mkdir()
    with tarfile.open(source, "r:gz") as archive:
        size = 0
        for index, member in enumerate(archive):
            parts = member.name.rstrip("/").split("/")
            size += member.size
            if (index >= 5000 or size > 48 * 2**20 or any(v in ("", ".", "..", ".git") for v in parts)
                    or not (member.isfile() or member.isdir())):
                raise ValueError("invalid_dependency_pack")
            if member.isfile():
                target = dest.joinpath(*parts)
                target.parent.mkdir(parents=True, exist_ok=True)
                with archive.extractfile(member) as data, target.open("xb") as output:
                    output.write(data.read())
    if builder == "rust":
        cfg = root / ".cargo"
        cfg.mkdir()
        (cfg / "config.toml").write_text('[source.crates-io]\nreplace-with="local"\n[source.local]\ndirectory="vendor"\n')


def dependencies(root, builder, packs, managed):
    if builder not in managed:
        return None
    key = pack_key(root, builder)
    if not key or key not in packs:
        raise ValueError("unapproved_manifest")
    restore_pack(root, builder, key, packs[key])
    return {"manifest": MANIFESTS[builder], "archive_sha256": packs[key], "state": "restored"}


def skill_hint(root):
    """Read a bounded, literal skill name. Instructions never become device policy."""
    path = root / "SKILL.md"
    if not path.is_file() or path.is_symlink():
        return None
    if not 0 < path.stat().st_size <= 16384:
        return {"state": "invalid_size"}
    data = path.read_bytes()
    result = {"state": "invalid_header", "sha256": hashlib.sha256(data).hexdigest()}
    header = data.decode("utf-8", errors="replace").splitlines()
    if header and header[0] == "---" and "---" in header[1:]:
        lines = header[1:header.index("---", 1)]
        names = [s[5:].strip() for s in lines if s.startswith("name:")]
        if len(names) == 1 and re.fullmatch(r"[a-z][a-z0-9-]{0,47}", names[0]):
            result.update(state="untrusted_hint", name=names[0])
    return result


def survey(root, requested, cache, packs=None, managed=()):
    signals = {"python": ("worker.py", "pyproject.toml", "requirements.txt", "main.py", "app.py", "setup.cfg"),
               "node": ("worker.js", "package.json"), "rust": ("Cargo.toml",),
               "go": ("go.mod",), "make": ("Makefile",)}
    found = [key for key, paths in signals.items() if any((root / p).is_file() for p in paths)]
    builder = requested or (found[0] if len(found) == 1 else None)
    result = {"detected": found, "builder": builder, "blocked": [], "ready": False}
    result["skill"] = skill_hint(root)
    # The extractor already bounds tree size and rejects links. Return only
    # selectable directories, never arbitrary repository text or commands.
    candidates = []
    queue = [root]
    ignored = {"target", "node_modules", "vendor", "dist", "build", "venv"}
    for folder in queue:
        for sub in sorted(folder.iterdir()):
            if (sub.name in ignored or sub.is_symlink() or not sub.is_dir()
                    or not re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9_.-]{0,62}", sub.name)):
                continue
            relative = sub.relative_to(root)
            if len(relative.parts) < 3 and len(queue) < 128:
                queue.append(sub)
            stacks = [k for k, names in signals.items() if any((sub / f).is_file() for f in names)]
            if stacks:
                candidates.append({"subdir": relative.as_posix(), "builders": stacks})
            if len(candidates) == 12:
                break
        if len(candidates) == 12:
            break
    result["projects"] = candidates
    if not builder:
        result["blocked"].append("choose_builder" if found else "unsupported_project")
        return result
    files, tools, entry, tests = CONTRACTS[builder]
    missing = [f for f in files if not (root / f).is_file()]
    if builder == "python" and not any(p.is_file() for p in root.glob("test*.py")):
        missing.append("test*.py")
    if builder == "go" and not any(p.is_file() for p in root.glob("*.go")):
        missing.append("*.go")
    required = [tool for tool in tools if not shutil.which(tool)]
    result.update(entry=entry, tests=tests, missing_files=missing, missing_tools=required,
                  tools=tools, editable=[entry] if (root / entry).is_file() and builder != "make" else [])
    if builder == "make":
        result["editable"] = ["Makefile"] if (root / "Makefile").is_file() else []
    aliases = {"python": ["main.py", "app.py", "src/main.py", "src/app.py"],
               "node": ["index.js", "app.js", "src/index.js"], "rust": ["src/lib.rs"]}
    hints = [f for f in aliases.get(builder, []) if (root / f).is_file()]
    result["adaptation"] = {"entry": entry, "possible_inputs": hints, "required": missing,
                            "test_command": tests, "template": builder+"-worker"}
    if missing:
        result["blocked"].append("worker_contract_missing")
    if required:
        result["blocked"].append("missing_toolchain")
    if builder == "python":
        try:
            deps, gaps = resolve(root, cache, True)
        except (ValueError, OSError, KeyError, TypeError, zipfile.BadZipFile):
            deps, gaps = [], ["dependency_unavailable"]
        result.update(dependencies=deps)
        result["blocked"].extend(gaps)
    if builder in managed:
        try:
            result["dependency_pack"] = dependencies(root, builder, packs, managed)
        except (OSError, ValueError, tarfile.TarError):
            result["blocked"].append("dependency_pack_unavailable")
    result["ready"] = not result["blocked"]
    return result


if __name__ == "__main__":
    opts = json.load(sys.stdin)
    if opts["mode"] == "manifests":
        print(json.dumps([key for b in MANIFESTS if (key := pack_key(Path.cwd(), b))]))
    elif opts["mode"] == "survey":
        print(json.dumps(survey(Path.cwd(), opts["builder"], opts["cache"], opts.get("packs",{}),opts.get("managed",[]))))
    elif opts["mode"] == "verify":
        # Each revision must declare the same exact, approved environment.
        # Never fall back to packages found in the image or a network installer.
        requirements, errors = pins(Path.cwd())
        if errors or [f"{name}=={version}" for name, version in requirements] != sorted(opts["cache"]):
            raise SystemExit("dependency_unavailable")
        _, errors = resolve(Path.cwd(), opts["cache"], True)
        if errors:
            raise SystemExit("dependency_unavailable")
    else:
        dependencies(Path.cwd(), opts["builder"], opts.get("packs",{}), opts.get("managed",[]))
        tools = CONTRACTS[opts["builder"]][1]
        if any(not shutil.which(t) for t in tools):
            raise SystemExit("missing_toolchain")
        if opts["builder"] == "python":
            _, errors = resolve(Path.cwd(), opts["cache"], True)
            if errors:
                raise SystemExit("dependency_unavailable")
