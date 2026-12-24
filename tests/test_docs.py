#!/usr/bin/env python3
"""Offline documentation checker tests."""

from __future__ import annotations

import importlib.util
import json
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location(
    "check_docs", ROOT / "scripts" / "check_docs.py"
)
check_docs = importlib.util.module_from_spec(SPEC)
assert SPEC.loader is not None
SPEC.loader.exec_module(check_docs)


def write_tree(root: Path) -> None:
    (root / "docs").mkdir()
    (root / "README.md").write_text("# Home\n\nSee [docs](docs/INDEX.md).\n", encoding="utf-8")
    (root / "docs" / "INDEX.md").write_text(
        "# Index\n\n## Start\n\nGo to [test](TEST.md#collect-a-real-report).\n",
        encoding="utf-8",
    )
    (root / "docs" / "TEST.md").write_text(
        "# Test\n\n## Collect a real report\n\nReady.\n",
        encoding="utf-8",
    )


class DocsCheckerTests(unittest.TestCase):
    def test_clean_fixture_passes(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_tree(root)
            errors = check_docs.check_tree(root, public_only=True)
            self.assertEqual(errors, [])

    def test_missing_link_fails_with_page_and_line(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_tree(root)
            (root / "docs" / "INDEX.md").write_text(
                "# Index\n\nSee [gone](missing.md).\n", encoding="utf-8"
            )
            errors = check_docs.check_tree(root, public_only=True)
        self.assertTrue(errors)
        self.assertTrue(any("docs/INDEX.md" in item and "missing.md" in item for item in errors), errors)

    def test_broken_fragment_fails(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_tree(root)
            (root / "docs" / "INDEX.md").write_text(
                "# Index\n\nSee [test](TEST.md#no-such-heading).\n", encoding="utf-8"
            )
            errors = check_docs.check_tree(root, public_only=True)
        self.assertTrue(any("no-such-heading" in item for item in errors), errors)

    def test_duplicate_heading_is_addressable(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_tree(root)
            (root / "docs" / "TEST.md").write_text(
                "# Test\n\n## Repeat\n\n## Repeat\n", encoding="utf-8"
            )
            (root / "docs" / "INDEX.md").write_text(
                "# Index\n\nSee [second](TEST.md#repeat-1).\n", encoding="utf-8"
            )
            errors = check_docs.check_tree(root, public_only=True)
        self.assertEqual(errors, [])

    def test_invalid_json_fence_fails(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_tree(root)
            (root / "docs" / "TEST.md").write_text(
                "# Test\n\n```json\n{bad\n```\n", encoding="utf-8"
            )
            errors = check_docs.check_tree(root, public_only=True)
        self.assertTrue(any("invalid JSON" in item for item in errors), errors)

    def test_invalid_shell_fence_fails(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_tree(root)
            (root / "docs" / "TEST.md").write_text(
                "# Test\n\n```sh\nif then\n```\n", encoding="utf-8"
            )
            errors = check_docs.check_tree(root, public_only=True)
        self.assertTrue(any("invalid shell" in item for item in errors), errors)

    def test_real_tree_passes(self):
        errors = check_docs.check_tree(ROOT)
        self.assertEqual(errors, [])

    def test_changed_action_and_missing_skill_fail(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for relative in (
                "docs/CLI.md",
                "docs/POLICY.md",
                "docs/LLM.md",
                "docs/SKILLS.md",
                "trusted/policy.json",
                "image/policy.json",
                "profiles/bench/policy.json",
                "trusted/llm.json",
                "image/llm.json",
                "image/llm.core.json",
                "profiles/bench/llm.json",
                "profiles/core/llm.json",
                "examples/bench/cases.jsonl",
            ):
                source = ROOT / relative
                target = root / relative
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(source.read_bytes())
            skills = ROOT / "trusted" / "skills"
            for skill in skills.glob("*/SKILL.md"):
                dest = root / skill.relative_to(ROOT)
                dest.parent.mkdir(parents=True, exist_ok=True)
                dest.write_text(skill.read_text(encoding="utf-8"), encoding="utf-8")
            policy = json.loads((root / "trusted" / "policy.json").read_text(encoding="utf-8"))
            policy["actions"] = list(policy["actions"]) + ["not.a.real.action"]
            (root / "trusted" / "policy.json").write_text(json.dumps(policy), encoding="utf-8")
            errors = check_docs.check_catalogs(root)
            self.assertTrue(any("trusted" in item for item in errors), errors)
            (root / "trusted" / "skills" / "home" / "SKILL.md").unlink()
            errors = check_docs.check_catalogs(root)
            self.assertTrue(any("skills" in item for item in errors), errors)

    def test_url_encoded_path_resolves(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_tree(root)
            (root / "docs" / "INDEX.md").write_text(
                "# Index\n\nSee [test](TEST%2Emd#collect-a-real-report).\n",
                encoding="utf-8",
            )
            errors = check_docs.check_tree(root, public_only=True)
        self.assertEqual(errors, [])

    def test_mismatched_core_manifest_fails(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for relative in (
                "docs/CLI.md",
                "docs/POLICY.md",
                "docs/LLM.md",
                "docs/SKILLS.md",
                "trusted/policy.json",
                "image/policy.json",
                "profiles/bench/policy.json",
                "trusted/llm.json",
                "image/llm.json",
                "image/llm.core.json",
                "profiles/bench/llm.json",
                "profiles/core/llm.json",
                "examples/bench/cases.jsonl",
            ):
                source = ROOT / relative
                target = root / relative
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(source.read_bytes())
            for skill in (ROOT / "trusted" / "skills").glob("*/SKILL.md"):
                dest = root / skill.relative_to(ROOT)
                dest.parent.mkdir(parents=True, exist_ok=True)
                dest.write_text(skill.read_text(encoding="utf-8"), encoding="utf-8")
            core = json.loads((root / "profiles" / "core" / "llm.json").read_text(encoding="utf-8"))
            core["driver"] = "stub"
            (root / "profiles" / "core" / "llm.json").write_text(
                json.dumps(core), encoding="utf-8"
            )
            errors = check_docs.check_catalogs(root)
        self.assertTrue(any("Core manifests" in item for item in errors), errors)

    def test_stale_case_count_fails(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for relative in (
                "docs/CLI.md",
                "docs/POLICY.md",
                "docs/LLM.md",
                "docs/SKILLS.md",
                "trusted/policy.json",
                "image/policy.json",
                "profiles/bench/policy.json",
                "trusted/llm.json",
                "image/llm.json",
                "image/llm.core.json",
                "profiles/bench/llm.json",
                "profiles/core/llm.json",
                "examples/bench/cases.jsonl",
            ):
                source = ROOT / relative
                target = root / relative
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(source.read_bytes())
            for skill in (ROOT / "trusted" / "skills").glob("*/SKILL.md"):
                dest = root / skill.relative_to(ROOT)
                dest.parent.mkdir(parents=True, exist_ok=True)
                dest.write_text(skill.read_text(encoding="utf-8"), encoding="utf-8")
            lines = (root / "examples" / "bench" / "cases.jsonl").read_text(encoding="utf-8").splitlines()
            (root / "examples" / "bench" / "cases.jsonl").write_text(
                "\n".join(lines[:-1]) + "\n", encoding="utf-8"
            )
            errors = check_docs.check_catalogs(root)
        self.assertTrue(any("case count" in item for item in errors), errors)


if __name__ == "__main__":
    unittest.main()
