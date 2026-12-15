"""Exercise local preview isolation with small, disposable Git histories."""
import os
from pathlib import Path
from contextlib import redirect_stderr
from io import StringIO
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from integration_build import combine, git, materialize, main


class PreviewTest(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.addCleanup(os.chdir, Path.cwd())
        os.chdir(temp.name)
        git("init", "-q", "-b", "integration")
        git("config", "user.name", "Fixture")
        git("config", "user.email", "fixture@example.invalid")
        git("config", "commit.gpgsign", "false")
        git("config", "core.hooksPath", "/dev/null")
        self.base = self.snapshot("shared", "base")
        git("switch", "-q", "-c", "feature")
        self.feature = self.snapshot("feature", "first")
        self.update = self.snapshot("feature", "next")
        git("switch", "-q", "-c", "gui", self.base)
        self.gui = self.snapshot("gui", "panel")
        git("switch", "-q", "integration")
        self.cache = Path.cwd() / "preview"
        self.cache.mkdir()

    def snapshot(self, file, content):
        Path(file).write_text(content + "\n")
        git("add", "--", file)
        git("commit", "-qm", "Fixture")
        return git("rev-parse", "HEAD")

    def test_combines_distinct_tips_and_reuses_unchanged_source(self):
        Path("shared").write_text("preserve\n")
        git("add", "shared")
        original = git("write-tree")
        plan = combine(self.base, [self.feature, self.gui], None)
        src = materialize(self.cache, plan["tree"])
        self.assertEqual((src / "feature").read_text(), "first\n")
        self.assertEqual((src / "gui").read_text(), "panel\n")
        self.assertEqual((src / "shared").read_text(), "base\n")
        timestamp = (src / "gui").stat().st_mtime_ns
        again = combine(self.base, [self.gui], None)
        materialize(self.cache, again["tree"])
        self.assertFalse((src / "feature").exists())
        self.assertEqual(timestamp, (src / "gui").stat().st_mtime_ns)
        self.assertEqual(git("write-tree"), original)
        self.assertEqual(git("rev-parse", "HEAD"), self.base)
        self.assertEqual(Path("shared").read_text(), "preserve\n")

    def test_reviewed_index_and_explicit_delta(self):
        git("restore", "--source", self.feature, "--staged", "--", "feature")
        tree = git("write-tree")
        plan = combine("HEAD", [self.feature + ".." + self.update], tree)
        self.assertEqual(plan["tree"], git("rev-parse", self.update + "^{tree}"))
        with self.assertRaises(SystemExit):
            combine("HEAD", [], "stale")

    def test_conflict_preserves_last_preview(self):
        src = materialize(self.cache, combine(self.base, [self.feature], None)["tree"])
        with self.assertRaisesRegex(SystemExit, "feature"):
            combine(self.base, [self.feature, self.update], None)
        self.assertEqual((src / "feature").read_text(), "first\n")

    def test_dirty_preview_is_protected(self):
        plan = combine(self.base, [self.gui], None)
        src = materialize(self.cache, plan["tree"])
        (src / "gui").write_text("manual edit\n")
        with self.assertRaisesRegex(SystemExit, "local edits"):
            materialize(self.cache, plan["tree"])
        self.assertEqual((src / "gui").read_text(), "manual edit\n")

    def test_untracked_preview_input_is_rejected(self):
        plan = combine(self.base, [self.gui], None)
        src = materialize(self.cache, plan["tree"])
        (src / "extra.png").write_bytes(b"extra")
        with self.assertRaisesRegex(SystemExit, "Untracked"):
            materialize(self.cache, plan["tree"])
        self.assertTrue((src / "extra.png").exists())

    def test_refuses_developer_branch(self):
        git("switch", "-q", "gui")
        with patch("sys.argv", ["integration_build.py", "--plan", "feature"]):
            with redirect_stderr(StringIO()), self.assertRaises(SystemExit):
                main()
