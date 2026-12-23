"""Exercise the publication hooks with synthetic commits and a disposable local remote."""

import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]


class PublicationTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.work = Path(folder.name)
        self.env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
        self.env.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)
        self.git("init", "-q", "-b", "main")
        self.git("config", "user.email", "test@example.invalid")
        self.git("config", "user.name", "Test")
        self.git("config", "core.hooksPath", ".githooks")
        shutil.copytree(ROOT / ".githooks", self.work / ".githooks")
        (self.work / "tools").mkdir()
        shutil.copy(ROOT / "tools/check_public_docs.py", self.work / "tools")
        self.stage("docs/planning.md", "# Planning with Factorium\n")
        self.git("commit", "-qm", "Ship guide")

    def git(self, *args, blocked=False):
        result = subprocess.run(
            ["git", *args], cwd=self.work, env=self.env, text=True, capture_output=True
        )
        if blocked:
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("private documentation checkout", result.stderr)
        else:
            self.assertEqual(result.returncode, 0, result.stderr)
        return result.stdout.strip()

    def stage(self, name, body):
        path = self.work / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(body, encoding="utf-8")
        self.git("add", "--", name)
        return path

    def test_index_instead_of_working_copy(self):
        guide = self.stage("README.md", "# Implementation plan\n")
        guide.write_text("# Product guide\n", encoding="utf-8")
        self.git("commit", "-qm", "Blocked", blocked=True)
        self.git("add", "README.md")
        guide.write_text("# Implementation plan\n", encoding="utf-8")
        self.git("commit", "-qm", "Publish only staged guide")

    def test_reserved_paths_and_private_references(self):
        for path, content in (
            ("notes/New Plan.MD", "draft"),
            ("docs/unreviewed.txt", "draft"),
            ("plans/example.json", "{}"),
            ("implementation-plan.yaml", "draft"),
            ("notes.pdf", "sample"),
            ("docs/planning.md", "## Phase 42\n"),
            ("docs/ai.md", "### F42 · Draft"),
            ("README.md", r"[notes](..\blueprints\notes.md)"),
            ("AGENTS.md", "**F42 evidence**"),
        ):
            with self.subTest(path=path):
                self.stage(path, content)
                self.git("commit", "-qm", "Blocked", blocked=True)
                self.git("restore", "--staged", "--", path)

    def test_push_checks_each_ref_and_deleted_history(self):
        self.git("init", "-q", "--bare", "remote.git")
        self.git("push", "./remote.git", "main")
        self.git("switch", "-qc", "topic")
        self.git("mv", "docs/planning.md", "draft.md")
        # Simulate a branch created in another clone without the commit hook.
        self.git("commit", "--no-verify", "-qm", "Rename")
        self.git("tag", "draft-tag")
        self.git("mv", "draft.md", "docs/planning.md")
        self.git("commit", "-qm", "Restore path")
        self.git("switch", "-q", "main")
        self.git("push", "./remote.git", "topic", blocked=True)
        self.git("push", "./remote.git", "draft-tag", blocked=True)
        self.assertEqual(
            self.git("ls-remote", "--heads", "./remote.git").count("refs/"), 1
        )


if __name__ == "__main__":
    unittest.main()
