import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import quality


class QualityTest(unittest.TestCase):
    @patch.object(quality, "changes", return_value=[
        (Path("launcher/a.cpp"), [[2, 7]]),
        (Path("libraries/LocalPeer/src/LocalPeer.cpp"), [[4, 8]]),
        (Path("launcher/b.h"), [[12, 14]]),
    ])
    @patch.object(quality, "llvm_tool", return_value="clang-tidy")
    @patch.object(quality.subprocess, "run")
    def test_parallel_shared_checks_preserve_filters_and_propagate_failure(self, run, llvm, changes):
        def invoke(command, *, check):
            self.assertTrue(check)
            if command[-1] == "launcher/b.h":
                raise subprocess.CalledProcessError(1, command)

        run.side_effect = invoke
        with self.assertRaises(subprocess.CalledProcessError):
            quality.tidy_checks("base")
        self.assertEqual(run.call_count, 3)
        commands = {call.args[0][-1]: call.args[0] for call in run.call_args_list}
        for path, lines in changes.return_value:
            command = commands[str(path)]
            self.assertIn("--warnings-as-errors=*", command)
            self.assertEqual("--config-file=.clang-tidy" in command, "LocalPeer" in path.parts)
            self.assertEqual(json.loads(command[-2].removeprefix("--line-filter=")),
                             [{"name": str(path), "lines": lines}])

    @patch.object(quality.subprocess, "run")
    @patch.object(quality, "tidy_checks")
    @patch.object(quality, "source_checks")
    @patch.object(quality, "changed_paths")
    @patch.object(quality, "git", side_effect=[b"\n", b"target\n", b"base\n", b""])
    def test_local_lint_uses_merge_base_and_lints_rust(self, git, paths, source, tidy, run):
        paths.return_value = [b"launcher/minecraft-workspace/src/main.rs"]
        with patch.object(quality.sys, "platform", "linux"):
            quality.local_lint("origin/main")
        git.assert_any_call("merge-base", "target", "HEAD")
        source.assert_called_once_with("base", local=True)
        tidy.assert_called_once_with("base", local=True)
        paths.assert_called_once_with("base")
        run.assert_called_once_with(
            ["cargo", "clippy", "--locked", "--manifest-path",
             "launcher/minecraft-workspace/Cargo.toml", "--features", "linux-lint", "--", "-D", "warnings"],
            check=True,
        )

    @patch.object(quality.subprocess, "run")
    @patch.object(quality, "tidy_checks")
    @patch.object(quality, "source_checks")
    @patch.object(quality, "changed_paths", return_value=[b"README.md"])
    @patch.object(quality, "git", side_effect=[b"\n", b"target\n", b"base\n", b""])
    def test_documentation_changes_skip_clippy(self, git, paths, source, tidy, run):
        quality.local_lint("origin/main")
        run.assert_not_called()

    @patch.object(quality, "source_checks")
    @patch.object(quality, "git", side_effect=[b"\n", b"target\n", b"base\n", b" M src.cpp\0"])
    def test_dirty_tracked_files_block_local_lint(self, git, source):
        with self.assertRaisesRegex(SystemExit, "Commit or stash tracked changes"):
            quality.local_lint("origin/main")
        source.assert_not_called()

    @patch.object(quality, "changes", return_value=[
        (Path("launcher/sheep/Sheep.h"), []),
        (Path("launcher/shared.cpp"), [[7, 8]]),
        (Path("launcher/minecraft-workspace/src/gpui.h"), [[1, 2]]),
    ])
    @patch.object(quality, "llvm_tool", return_value="clang-tidy")
    @patch.object(quality.subprocess, "run", return_value=subprocess.CompletedProcess([], 0, stderr=b""))
    def test_tidy_covers_whole_changed_sheep_files_locally(self, run, llvm, changes):
        with TemporaryDirectory() as build, patch.dict(quality.os.environ, SHEEP_BUILD_DIR=build):
            with self.assertRaisesRegex(SystemExit, "Prepare a CMake compilation database"):
                quality.tidy_checks("base", local=True)
            Path(build, "compile_commands.json").touch()
            quality.tidy_checks("base", local=True)
            sheep, shared = [call.args[0] for call in run.call_args_list]
            self.assertEqual(sheep[-2:], ["--header-filter=.*/launcher/sheep/.*", "launcher/sheep/Sheep.h"])
            self.assertEqual(json.loads(shared[-2].removeprefix("--line-filter=")),
                             [{"name": "launcher/shared.cpp", "lines": [[7, 8]]}])
            self.assertEqual(sheep[1:3], ["-p", build])
            run.reset_mock()
            quality.tidy_checks("base")
            run.assert_called_once_with(shared, check=True)

    @patch.object(quality, "changes", return_value=[(Path("launcher/sheep/Sheep.cpp"), [[1, 2]])])
    @patch.object(quality, "llvm_tool", return_value="clang-tidy")
    @patch.object(quality.subprocess, "run",
                  return_value=subprocess.CompletedProcess([], 0, stderr=b"Compile command not found."))
    def test_tidy_fails_if_clang_tidy_skips_a_file(self, run, llvm, changes):
        with TemporaryDirectory() as build, patch.dict(quality.os.environ, SHEEP_BUILD_DIR=build):
            Path(build, "compile_commands.json").touch()
            with self.assertRaisesRegex(SystemExit, "Refresh the compilation database"):
                quality.tidy_checks("base", local=True)

    @patch.object(quality.shutil, "which", side_effect=[None, "/opt/bin/brew", "/opt/llvm/bin/clang-format"])
    @patch.object(quality.subprocess, "run", return_value=subprocess.CompletedProcess([], 0, b"/opt/llvm\n"))
    def test_uses_homebrew_llvm_off_path(self, run, which):
        self.assertEqual(quality.llvm_tool("clang-format", local=True), "/opt/llvm/bin/clang-format")
        run.assert_called_once_with(["/opt/bin/brew", "--prefix", "llvm"], capture_output=True)
        which.assert_called_with("/opt/llvm/bin/clang-format")
