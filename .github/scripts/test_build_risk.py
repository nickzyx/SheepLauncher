import json
import subprocess
import unittest
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
from unittest.mock import patch

import build_risk
from build_risk import LINUX, MACOS, Plan, select_plan


DOCS = b"README.md"
RUST = b"launcher/minecraft-workspace/src/workspace/panes.rs"
ASSET = b"launcher/minecraft-workspace/resources/workspace-icons/cards.json"
INTEGRATION = b"launcher/minecraft-workspace/src/backend.rs"
CPP = b"launcher/sheep/main.cpp"
BUILD = b"CMakeLists.txt"
CARGO = b"launcher/minecraft-workspace/Cargo.toml"
CI = b".github/workflows/ci.yml"
FULL_MACOS = Plan(build=True, clippy=(MACOS,), tidy=(MACOS,))
FULL_DUAL = Plan(build=True, clippy=(MACOS, LINUX), tidy=(MACOS, LINUX))


class BuildRiskTest(unittest.TestCase):
    def test_python_scenarios_only_need_source_checks(self):
        case = b"qa/scenarios/launching/account.py"
        for event in ("push", "pull_request"):
            self.assertEqual(select_plan(event, [case, DOCS]), Plan())
            self.assertEqual(select_plan(event, [case], full_build=True), FULL_MACOS)
            for other in (CPP, RUST, INTEGRATION, CARGO, CI):
                self.assertEqual(select_plan(event, [case, other]), select_plan(event, [other]))
            for path in (b"qa/run.py", b"qa/scenarios/launching/recovery.pl", b"qa/build-sheep.sh",
                         b"qa/scenarios2/test.py", b"qa/scenarios/foo.swift"):
                self.assertEqual(select_plan(event, [path]), FULL_MACOS)

    def test_ready_pull_request_selects_checks_independently(self):
        cases = (
            ([], Plan()),
            ([DOCS], Plan()),
            ([RUST, DOCS], Plan(clippy=(LINUX,))),
            ([ASSET], Plan(clippy=(LINUX,))),
            ([INTEGRATION], Plan(build=True, clippy=(MACOS,))),
            ([CPP], Plan(build=True, tidy=(MACOS,))),
            ([RUST, CPP], Plan(build=True, clippy=(LINUX,), tidy=(MACOS,))),
            ([INTEGRATION, CPP], FULL_MACOS),
            ([RUST, INTEGRATION], Plan(build=True, clippy=(MACOS,))),
            ([BUILD], FULL_MACOS),
            ([CARGO], FULL_DUAL),
            ([CI], FULL_DUAL),
            ([b"new-directory/custom-input.unknown"], FULL_MACOS),
        )
        for paths, expected in cases:
            with self.subTest(paths=paths):
                self.assertEqual(select_plan("pull_request", paths), expected)

    def test_draft_and_ready_pull_requests(self):
        for paths in ([DOCS], [RUST], [CPP], [CI]):
            with self.subTest(paths=paths):
                self.assertEqual(select_plan("pull_request", paths, draft=True), Plan())
        self.assertEqual(select_plan("pull_request", [CPP], draft=False), Plan(build=True, tidy=(MACOS,)))
        self.assertEqual(select_plan("pull_request", [DOCS], draft=True, full_build=True), FULL_MACOS)
        self.assertEqual(select_plan("pull_request", [CI], draft=True, full_build=True), FULL_DUAL)
        self.assertEqual(select_plan("pull_request", [RUST], full_build=True), FULL_MACOS)

    def test_main_push_uses_macos_only_for_relevant_checks(self):
        cases = (
            ([], Plan()),
            ([DOCS], Plan()),
            ([RUST, DOCS], Plan(build=True, clippy=(MACOS,))),
            ([ASSET], Plan(build=True, clippy=(MACOS,))),
            ([INTEGRATION], Plan(build=True, clippy=(MACOS,))),
            ([CPP], Plan(build=True, tidy=(MACOS,))),
            ([RUST, CPP], FULL_MACOS),
            ([BUILD], FULL_MACOS),
            ([CARGO], FULL_MACOS),
            ([CI], FULL_MACOS),
        )
        for paths, expected in cases:
            with self.subTest(paths=paths):
                self.assertEqual(select_plan("push", paths), expected)

    def test_manual_scheduled_and_unknown_events_use_all_macos_checks(self):
        for event in ("workflow_dispatch", "schedule", None):
            with self.subTest(event=event):
                self.assertEqual(select_plan(event, [DOCS]), FULL_MACOS)

    def test_documentation_inside_build_and_rust_directories(self):
        paths = (
            b"cmake/vcpkg-triplets/README.md",
            b"nix/README.md",
            b"launcher/minecraft-workspace/resources/README.md",
            b".github/PULL_REQUEST_TEMPLATE.md",
            b"LICENSE",
        )
        self.assertEqual(select_plan("pull_request", paths), Plan())

    def test_rust_user_interface_and_assets_use_linux_clippy(self):
        paths = (
            b"launcher/minecraft-workspace/src/workspace/account_window/preview.rs",
            b"launcher/minecraft-workspace/src/keybindings.rs",
            b"launcher/minecraft-workspace/src/icons/lucide/package.svg",
            b"launcher/minecraft-workspace/examples/themes/Cypress/theme.json",
        )
        for path in paths:
            with self.subTest(path=path):
                self.assertEqual(select_plan("pull_request", [path]), Plan(clippy=(LINUX,)))

    def test_rust_native_integration_uses_macos_clippy_and_build(self):
        paths = (
            b"launcher/minecraft-workspace/src/shaders.metal",
            b"launcher/minecraft-workspace/src/game_window_agent.m",
            b"launcher/minecraft-workspace/src/game_gl_preview.h",
            b"launcher/minecraft-workspace/src/macos.rs",
            b"launcher/minecraft-workspace/src/macos/shortcuts.rs",
            b"launcher/minecraft-workspace/src/launch.rs",
            b"launcher/minecraft-workspace/src/backend/cross_process.rs",
            b"launcher/minecraft-workspace/src/client.rs",
            b"launcher/minecraft-workspace/src/main.rs",
            b"launcher/minecraft-workspace/src/workspace/account_window/login.rs",
            b"launcher/minecraft-workspace/src/workspace/sheep.rs",
            b"launcher/minecraft-workspace/src/generated_ffi.rs",
            b"launcher/minecraft-workspace/src/bridge.rs",
            b"launcher/minecraft-workspace/src/protocol/transport.rs",
        )
        for path in paths:
            with self.subTest(path=path):
                self.assertEqual(select_plan("pull_request", [path]), Plan(build=True, clippy=(MACOS,)))

    def test_ci_and_cargo_inputs_validate_both_platforms(self):
        paths = (
            b".clang-tidy",
            b".github/actions/package/macos/action.yml",
            b".github/scripts/configure-backend.sh",
            b".github/workflows/clippy.yml",
            b"launcher/minecraft-workspace/.cargo/config.toml",
            b"launcher/minecraft-workspace/Cargo.lock",
            b"launcher/minecraft-workspace/build.rs",
        )
        for path in paths:
            with self.subTest(path=path):
                self.assertEqual(select_plan("pull_request", [path]), FULL_DUAL)

    def test_other_build_inputs_use_all_macos_checks(self):
        paths = (
            b"libraries/javacheck/CMakeLists.txt",
            b"CMakePresets.json",
            b"cmake/GetGitRevisionDescription.cmake.in",
            b"cmake/vcpkg",
            b"libraries/libnbtplusplus",
            b".gitmodules",
            b"vcpkg-configuration.json",
            b"libraries/javacheck/JavaCheck.java",
            b"branding/macos/SheepLauncher.icns",
            b"program_info/AdhocSignedApp.entitlements",
            b"macos/asset.json",
            b"packaging/installer.json",
        )
        for path in paths:
            with self.subTest(path=path):
                self.assertEqual(select_plan("pull_request", [path]), FULL_MACOS)

    def run_cli(self, event, *, base=None, output=b"", error=None, draft=False, full_build=False):
        stdout, stderr = StringIO(), StringIO()
        args = {"GITHUB_EVENT_NAME": event, "DRAFT": str(draft).lower(), "FULL_BUILD": str(full_build).lower()}
        if base is not None:
            args["BASE_SHA"] = base
        with patch.dict(build_risk.os.environ, args, clear=True):
            with patch.object(build_risk.subprocess, "run", side_effect=error) as git:
                git.return_value.stdout = output
                with redirect_stdout(stdout), redirect_stderr(stderr):
                    build_risk.main(["--plan"])
        outputs = dict(line.split("=", 1) for line in stdout.getvalue().splitlines())
        self.assertEqual(set(outputs), {"build", "clippy", "tidy"})
        return Plan(
            build=json.loads(outputs["build"]),
            clippy=tuple(json.loads(outputs["clippy"])),
            tidy=tuple(json.loads(outputs["tidy"])),
        ), stderr.getvalue(), git

    def test_pull_request_compares_first_parent_with_head(self):
        plan, _, git = self.run_cli("pull_request", output=DOCS + b"\0")
        self.assertEqual(plan, Plan())
        command = git.call_args.args[0]
        self.assertEqual(command[-3:], ["HEAD^", "HEAD", "--"])
        self.assertIn("--no-renames", command)
        self.assertIn("--ignore-submodules=none", command)
        self.assertIn("-z", command)
        self.assertTrue(git.call_args.kwargs["check"])

    def test_push_compares_against_the_previous_tip(self):
        plan, _, git = self.run_cli("push", base="a" * 40, output=RUST + b"\0" + CPP + b"\0")
        self.assertEqual(plan, FULL_MACOS)
        self.assertEqual(git.call_args.args[0][-3:], ["a" * 40, "HEAD", "--"])

    def test_deleted_and_renamed_paths_are_classified(self):
        for output in (CPP + b"\0", DOCS + b"\0" + CPP + b"\0", CPP + b"\0" + DOCS + b"\0"):
            with self.subTest(output=output):
                plan, _, _ = self.run_cli("pull_request", output=output)
                self.assertEqual(plan, Plan(build=True, tidy=(MACOS,)))

    def test_git_paths_with_non_utf8_bytes_and_line_breaks(self):
        path = b"launcher/minecraft-workspace/src/foo\xff \t\nbar.metal\0"
        plan, _, _ = self.run_cli("pull_request", output=path)
        self.assertEqual(plan, Plan(build=True, clippy=(MACOS,)))

    def test_failed_or_malformed_diff_selects_full_build(self):
        git_failure = subprocess.CalledProcessError(128, ["git", "diff"])
        cases = ((git_failure, b""), (FileNotFoundError(), b""), (None, b"README.md"), (None, b"\0"))
        for error, output in cases:
            with self.subTest(error=error, output=output):
                plan, stderr, _ = self.run_cli("pull_request", output=output, error=error)
                self.assertEqual(plan, FULL_MACOS)
                self.assertIn("Selecting all macOS checks", stderr)

    def test_missing_push_base_does_not_skip_checks(self):
        plan, stderr, git = self.run_cli("push")
        self.assertEqual(plan, FULL_MACOS)
        self.assertIn("Selecting all macOS checks", stderr)
        git.assert_not_called()

    def test_draft_with_no_label_does_not_read_the_diff(self):
        plan, _, git = self.run_cli("pull_request", draft=True)
        self.assertEqual(plan, Plan())
        git.assert_not_called()
        plan, _, git = self.run_cli("pull_request", draft=True, full_build=True, output=DOCS + b"\0")
        self.assertEqual(plan, FULL_MACOS)
        git.assert_called_once()


if __name__ == "__main__":
    unittest.main()
