#!/usr/bin/env python3
"""Offline documentation checks for public pages, catalogs and case counts."""

from __future__ import annotations

import json
import re
import subprocess
import sys
from collections import Counter
from pathlib import Path
from urllib.parse import unquote

ROOT = Path(__file__).resolve().parents[1]
LINK = re.compile(r"(?<!!)\[([^\]]*)\]\(([^)]+)\)")
HEADING = re.compile(r"^(#{1,6})\s+(.*)$")
FENCE = re.compile(r"^```([^\n`]*)\n(.*?)^```", re.M | re.S)
PUBLIC_PAGES = (
    "README.md",
    "SKILL.md",
    "profiles/README.md",
    "examples/bench/README.md",
)


def public_markdown(root: Path) -> list[Path]:
    pages = [root / relative for relative in PUBLIC_PAGES if (root / relative).is_file()]
    pages.extend(sorted((root / "skills").glob("*/SKILL.md")))
    docs = root / "docs"
    if docs.is_dir():
        pages.extend(sorted(docs.glob("*.md")))
    return pages


def strip_fences(text: str) -> str:
    return FENCE.sub("", text)


def slugify(title: str) -> str:
    text = re.sub(r"<[^>]+>", "", title).strip().lower()
    text = re.sub(r"[^\w\- ]+", "", text, flags=re.U)
    return re.sub(r"\s+", "-", text).strip("-")


def heading_ids(text: str) -> set[str]:
    counts: dict[str, int] = {}
    found: set[str] = set()
    for line in strip_fences(text).splitlines():
        match = HEADING.match(line)
        if not match:
            continue
        base = slugify(match.group(2))
        seen = counts.get(base, 0)
        counts[base] = seen + 1
        found.add(base if seen == 0 else f"{base}-{seen}")
    return found


def check_links(root: Path, pages: list[Path]) -> list[str]:
    errors: list[str] = []
    heading_cache: dict[Path, set[str]] = {}
    for page in pages:
        text = page.read_text(encoding="utf-8")
        visible = strip_fences(text)
        for line_no, line in enumerate(visible.splitlines(), start=1):
            for _label, target in LINK.findall(line):
                href = target.strip()
                if href.startswith(("http://", "https://", "mailto:")):
                    continue
                path_part, _, fragment = href.partition("#")
                path_part = unquote(path_part)
                dest = page if not path_part else (page.parent / path_part).resolve()
                try:
                    dest.relative_to(root.resolve())
                except ValueError:
                    errors.append(f"{page.relative_to(root)}:{line_no}: link escapes tree: {href}")
                    continue
                if path_part and not dest.exists():
                    errors.append(
                        f"{page.relative_to(root)}:{line_no}: missing link {href}"
                    )
                    continue
                if fragment:
                    target_page = dest if dest.suffix == ".md" else dest
                    if target_page.is_dir():
                        continue
                    if target_page not in heading_cache:
                        if target_page.is_file() and target_page.suffix == ".md":
                            heading_cache[target_page] = heading_ids(
                                target_page.read_text(encoding="utf-8")
                            )
                        else:
                            heading_cache[target_page] = set()
                    if fragment not in heading_cache[target_page]:
                        errors.append(
                            f"{page.relative_to(root)}:{line_no}: broken fragment {href}"
                        )
    return errors


def check_fences(root: Path, pages: list[Path]) -> list[str]:
    errors: list[str] = []
    for page in pages:
        text = page.read_text(encoding="utf-8")
        for match in FENCE.finditer(text):
            lang = match.group(1).strip().split()[0] if match.group(1).strip() else ""
            body = match.group(2)
            start = text[: match.start()].count("\n") + 1
            if lang == "json":
                try:
                    json.loads(body)
                except json.JSONDecodeError as exc:
                    errors.append(
                        f"{page.relative_to(root)}:{start}: invalid JSON ({exc.msg})"
                    )
            if lang in {"sh", "shell", "bash"}:
                snippet = re.sub(r"<[^>\n]+>", "PLACEHOLDER", body)
                checked = subprocess.run(
                    ["bash", "-n"],
                    input=snippet,
                    text=True,
                    capture_output=True,
                    check=False,
                )
                if checked.returncode != 0:
                    errors.append(
                        f"{page.relative_to(root)}:{start}: invalid shell ({checked.stderr.strip()})"
                    )
    return errors


def column(table: str, index: int):
    for line in table.splitlines():
        if line.startswith("| "):
            yield from re.findall(r"`([^`]+)`", line.split("|")[index])


def compare(label: str, actual, expected) -> list[str]:
    left, right = Counter(actual), Counter(expected)
    if left != right:
        return [f"{label} missing {right - left}, extra {left - right}"]
    return []


def check_catalogs(root: Path) -> list[str]:
    errors: list[str] = []
    cli_path = root / "docs" / "CLI.md"
    policy_path = root / "docs" / "POLICY.md"
    if not cli_path.is_file() or not policy_path.is_file():
        return errors
    cli = cli_path.read_text(encoding="utf-8").split("### do\n", 1)[1].split("## Action output", 1)[0]
    bench = (
        policy_path.read_text(encoding="utf-8")
        .split("| Purpose | Action names |", 1)[1]
        .split("\n\n", 1)[0]
    )
    for relative in ("trusted", "image", "profiles/bench"):
        policy = json.loads((root / relative / "policy.json").read_text(encoding="utf-8"))
        names = column(bench, 2) if relative == "profiles/bench" else column(cli, 1)
        errors.extend(compare(relative, names, policy["actions"]))
    llm_doc = (root / "docs" / "LLM.md").read_text(encoding="utf-8")
    manifests = (
        "trusted/llm.json",
        "image/llm.json",
        "image/llm.core.json",
        "profiles/bench/llm.json",
    )
    for relative in manifests:
        model = json.loads((root / relative).read_text(encoding="utf-8"))
        runtime = model["runtime"]
        expected = [model["driver"], *(str(runtime[key]) for key in ("context", "max_tokens", "threads"))]
        link = f"](../{relative})"
        rows = [line for line in llm_doc.splitlines() if link in line]
        if len(rows) != 1 or [item.strip(" `") for item in rows[0].split("|")[2:-1]] != expected:
            errors.append(f"Check the model row for {relative}")
    core_a = json.loads((root / "profiles" / "core" / "llm.json").read_text(encoding="utf-8"))
    core_b = json.loads((root / "image" / "llm.core.json").read_text(encoding="utf-8"))
    if core_a != core_b:
        errors.append("Core manifests differ")
    skills = re.findall(
        r"\]\(\.\./(trusted/skills/[^/]+/SKILL\.md)\)",
        (root / "docs" / "SKILLS.md").read_text(encoding="utf-8"),
    )
    errors.extend(
        compare(
            "skills",
            skills,
            [str(path.relative_to(root)) for path in (root / "trusted" / "skills").glob("*/SKILL.md")],
        )
    )
    cases_path = root / "examples" / "bench" / "cases.jsonl"
    if cases_path.is_file():
        cases = [
            json.loads(line)
            for line in cases_path.read_text(encoding="utf-8").splitlines()
            if line.strip()
        ]
        if len(cases) != 100:
            errors.append(f"case count {len(cases)} != 100")
        reserved = sum(1 for case in cases if case.get("reserved"))
        if reserved != 20:
            errors.append(f"reserved count {reserved} != 20")
    return errors


def documented_commands(cli_text: str) -> list[str]:
    if "## Commands" not in cli_text:
        return []
    table = cli_text.split("## Commands", 1)[1].split("### Package decisions", 1)[0]
    commands = []
    for line in table.splitlines():
        if not line.startswith("| `"):
            continue
        match = re.match(r"\| `([a-z][a-z0-9-]*)", line)
        if match:
            commands.append(match.group(1))
    return commands


def check_help(root: Path) -> list[str]:
    binary = root / "target" / "debug" / "useless"
    cli = root / "docs" / "CLI.md"
    if not cli.is_file():
        return []
    documented = documented_commands(cli.read_text(encoding="utf-8"))
    if not binary.is_file():
        return ["CLI help check needs target/debug/useless"]
    help_text = subprocess.run(
        [str(binary), "--help"],
        capture_output=True,
        text=True,
        check=False,
    )
    if help_text.returncode != 0:
        return [f"CLI help failed: {help_text.stderr.strip()}"]
    missing = [command for command in documented if command not in help_text.stdout]
    extra = [
        command
        for command in re.findall(r"^  ([a-z][a-z0-9-]*)\s", help_text.stdout, re.M)
        if command not in documented and command != "help"
    ]
    errors = [
        f"docs/CLI.md: help missing {command} (docs/CLI.md Commands vs target/debug/useless --help)"
        for command in missing
    ]
    errors.extend(
        f"docs/CLI.md: undocumented help command {command} (target/debug/useless --help)"
        for command in extra
    )
    return errors


def check_tree(root: Path, public_only: bool = False) -> list[str]:
    pages = public_markdown(root)
    errors = check_links(root, pages)
    errors.extend(check_fences(root, pages))
    if not public_only:
        errors.extend(check_catalogs(root))
        errors.extend(check_help(root))
    return errors


def main(argv: list[str] | None = None) -> int:
    errors = check_tree(ROOT)
    if errors:
        for error in errors:
            print(error, file=sys.stderr)
        return 1
    print("docs: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
