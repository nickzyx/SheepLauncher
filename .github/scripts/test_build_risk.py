import subprocess
import unittest
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
from unittest.mock import patch

import build_risk


class BuildRiskTest(unittest.TestCase):
    def test_build_inputs_are_high_risk(self):
        paths = (
            b"CMakeLists.txt",
            b"libraries/javacheck/CMakeLists.txt",
            b"CMakePresets.json",
            b"cmake/GetGitRevisionDescription.cmake.in",
            b"cmake/vcpkg",
            b"libraries/libnbtplusplus",
            b".gitmodules",
            b"vcpkg-configuration.json",
            b"launcher/minecraft-workspace/Cargo.lock",
            b"launcher/minecraft-workspace/Cargo.toml",
            b"launcher/minecraft-workspace/.cargo/config.toml",
            b"launcher/minecraft-workspace/build.rs",
            b"launcher/minecraft-workspace/src/shaders.metal",
            b"launcher/minecraft-workspace/src/game_window_agent.m",
            b"launcher/minecraft-workspace/src/game_gl_preview.h",
            b"launcher/minecraft-workspace/src/macos.rs",
            b"launcher/minecraft-workspace/src/macos/shortcuts.rs",
            b"launcher/minecraft-workspace/src/launch.rs",
            b"launcher/minecraft-workspace/src/backend.rs",
            b"launcher/minecraft-workspace/src/backend/cross_process.rs",
            b"launcher/minecraft-workspace/src/client.rs",
            b"launcher/minecraft-workspace/src/main.rs",
            b"launcher/minecraft-workspace/src/workspace/account_window/login.rs",
            b"launcher/minecraft-workspace/src/workspace/sheep.rs",
            b"launcher/sheep/main.cpp",
            b"launcher/JavaCommon.cpp",
            b"libraries/javacheck/JavaCheck.java",
            b"branding/sheep/macos/SheepLauncher.icns",
            b"program_info/AdhocSignedApp.entitlements",
            b".github/actions/package/macos/action.yml",
            b".github/scripts/configure-backend.sh",
            b".github/workflows/ci.yml",
            b"macos/asset.json",
            b"packaging/installer.json",
            b"app/Window.swift",
            b"app/Sheep.xcodeproj/contents.xml",
            b"app/generated_ffi.rs",
            b"app/bridge.rs",
            b"app/protocol/transport.rs",
        )
        for path in paths:
            with self.subTest(path=path):
                self.assertTrue(build_risk.risky_path(path))

    def test_ordinary_ui_and_docs_stay_on_the_cheap_path(self):
        paths = (
            b"launcher/minecraft-workspace/src/workspace/account_window/preview.rs",
            b"launcher/minecraft-workspace/src/workspace/panes.rs",
            b"launcher/minecraft-workspace/src/keybindings.rs",
            b"launcher/minecraft-workspace/src/icons/lucide/package.svg",
            b"README.md",
            b"cmake/vcpkg-triplets/README.md",
            b"nix/README.md",
        )
        for path in paths:
            with self.subTest(path=path):
                self.assertFalse(build_risk.risky_path(path))

    def test_deleted_and_renamed_paths_are_classified(self):
        low = b"docs/old-bridge.md\0"
        high = b"launcher/minecraft-workspace/src/backend.rs\0"
        for output in (high, low + high, high + low):
            with self.subTest(output=output):
                self.assertTrue(build_risk.diff_contains_risky_paths(output))

    def test_git_paths_with_non_utf8_bytes_and_line_breaks(self):
        self.assertTrue(build_risk.diff_contains_risky_paths(b"foo\xff \t\nbar.metal\0"))
        self.assertFalse(build_risk.diff_contains_risky_paths(b"notes\nCargo.toml\0"))
        self.assertFalse(build_risk.diff_contains_risky_paths(b""))

    def test_lint_runners(self):
        for event in ("pull_request", "push", "workflow_dispatch"):
            for label in (False, True):
                for path in (b"README.md", b"launcher/sheep/main.cpp", b".github/workflows/clippy.yml",
                             b".clang-tidy", b"launcher/minecraft-workspace/Cargo.toml"):
                    with self.subTest(event=event, label=label, path=path):
                        runners = build_risk.lint_runners(event, label, build_risk.risky_path(path), [path])
                        if event != "pull_request":
                            self.assertEqual(runners, ["macos-26"])
                        elif path == b"README.md" and not label:
                            self.assertEqual(runners, ["ubuntu-26.04"])
                        elif path in (b"README.md", b"launcher/sheep/main.cpp"):
                            self.assertEqual(runners, ["macos-26"])
                        else:
                            self.assertEqual(runners, ["macos-26", "ubuntu-26.04"])

    def test_command_compares_first_parent_with_head(self):
        stdout = StringIO()
        with patch.object(build_risk.subprocess, "run") as run, redirect_stdout(stdout):
            run.return_value.stdout = b"README.md\0"
            build_risk.main()
        self.assertEqual(stdout.getvalue(), "false\n")
        command = run.call_args.args[0]
        self.assertEqual(command[-3:], ["HEAD^", "HEAD", "--"])
        self.assertIn("--no-renames", command)
        self.assertIn("--ignore-submodules=none", command)
        self.assertIn("-z", command)
        self.assertTrue(run.call_args.kwargs["check"])

    def test_failed_or_malformed_diff_selects_full_build(self):
        git_failure = subprocess.CalledProcessError(128, ["git", "diff"])
        for error, output in ((git_failure, b""), (FileNotFoundError(), b""), (None, b"README.md")):
            with self.subTest(error=error, output=output):
                stdout, stderr = StringIO(), StringIO()
                with patch.object(build_risk.subprocess, "run", side_effect=error) as run:
                    run.return_value.stdout = output
                    with redirect_stdout(stdout), redirect_stderr(stderr):
                        build_risk.main()
                self.assertEqual(stdout.getvalue(), "true\n")
                self.assertIn("Selecting the full macOS build", stderr.getvalue())


if __name__ == "__main__":
    unittest.main()
