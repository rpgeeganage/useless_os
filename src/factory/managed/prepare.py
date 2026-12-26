"""Run only in the fresh sandbox with python3 -I -S before any project code."""
import json
from pathlib import Path
import sys
import tarfile

root = Path.cwd()
spec = json.load(sys.stdin)
archive = root / "source.tar.gz"
with tarfile.open(archive, "r:gz") as source:
    size = 0
    for index, member in enumerate(source):
        parts = member.name.rstrip("/").split("/")
        if (index >= 10000 or any(p in ("", ".", "..", ".git") for p in parts)
                or not (member.isfile() or member.isdir())):
            raise ValueError("Unsupported archive entry")
        if member.isdir():
            continue
        size += member.size
        if size > 64 * 1024 * 1024 or len(parts) < 2:
            raise ValueError("Unsupported archive size or layout")
        dest = root.joinpath(*parts[1:])
        dest.parent.mkdir(parents=True, exist_ok=True)
        with source.extractfile(member) as src, dest.open("xb") as dst:
            dst.write(src.read())
        if member.mode & 0o111:
            dest.chmod(0o700)
archive.unlink()
base = root / spec["subdir"]
if not base.is_dir():
    raise ValueError("Project subdirectory missing")
result = {}
for name in spec["paths"]:
    path = base / name
    if path.exists() and (not path.is_file() or path.stat().st_size > 16384):
        raise ValueError("Input file unavailable")
    result[name] = path.read_bytes().decode("utf-8") if path.exists() else None
for name, text in spec["files"].items():
    path = base / name
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(text.encode("utf-8"))
print(json.dumps(result, ensure_ascii=False))
