#!/usr/bin/env python3
"""Select the full macOS build for changes that can affect native integration."""

import json
import os
import subprocess
import sys


RISKY_DIRECTORIES = (
    b".github/actions/",
    b".github/scripts/",
    b".github/workflows/",
    b"buildconfig/",
    b"cmake/",
    b"launcher/macsandbox/",
    b"launcher/minecraft-workspace/src/backend/",
    b"launcher/sheep/",
    b"libraries/",
    b"nix/",
    b"program_info/",
    b"scripts/",
)

RISKY_PATHS = {
    b".gitmodules",
    b".clang-tidy",
    b"cmake/vcpkg",
    b"libraries/libnbtplusplus",
    b"launcher/Launcher.in",
    b"launcher/minecraft-workspace/src/backend.rs",
    b"launcher/minecraft-workspace/src/client.rs",
    b"launcher/minecraft-workspace/src/launch.rs",
    b"launcher/minecraft-workspace/src/main.rs",
    b"launcher/minecraft-workspace/src/workspace/account_window/login.rs",
    b"launcher/minecraft-workspace/src/workspace/sheep.rs",
}

RISKY_FILENAMES = {
    b"CMakeLists.txt",
    b"CMakePresets.json",
    b"CMakeUserPresets.json",
    b"Cargo.lock",
    b"Cargo.toml",
    b"GNUmakefile",
    b"Makefile",
    b"bridge.rs",
    b"build.rs",
    b"ffi.rs",
    b"flake.lock",
    b"macos.rs",
    b"protocol.rs",
    b"rust-toolchain",
    b"rust-toolchain.toml",
    b"vcpkg-configuration.json",
    b"vcpkg.json",
}

RISKY_SUFFIXES = (
    b".c", b".cc", b".cpp", b".cxx", b".h", b".hh", b".hpp", b".hxx", b".inc",
    b".m", b".mm", b".swift", b".metal", b".cmake", b".cmake.in", b".nix", b".sh",
    b".entitlements", b".plist", b".plist.in", b".pbxproj", b".xcconfig",
    b"_bridge.rs", b"_ffi.rs", b"_protocol.rs",
)

RISKY_COMPONENTS = {b".cargo", b"bridge", b"ffi", b"macos", b"packaging", b"protocol"}


def risky_path(path):
    components = path.split(b"/")
    name = components[-1]
    if path in RISKY_PATHS or name in RISKY_FILENAMES or path.endswith(RISKY_SUFFIXES):
        return True
    if path.endswith((b".md", b".rst", b".adoc")):
        return False
    return path.startswith(RISKY_DIRECTORIES) or any(
        component in RISKY_COMPONENTS or component.endswith(b".xcodeproj")
        for component in components[:-1]
    )


def diff_contains_risky_paths(output):
    if not output:
        return False
    fields = output.split(b"\0")
    if fields[-1] or b"" in fields[:-1]:
        raise ValueError("invalid NUL-delimited Git output")
    return any(risky_path(path) for path in fields[:-1])


def lint_runners(event, full_build, risky, paths):
    linux = "ubuntu-26.04"
    mac = "macos-26"
    if event != "pull_request":
        return [mac]
    if not risky and not full_build:
        return [linux]
    # Changes to CI must exercise the Linux path before they reach ordinary PRs.
    if any(path.startswith((b".github/scripts/", b".github/workflows/"))
           or path.rsplit(b"/", 1)[-1] in {b".clang-tidy", b"Cargo.toml", b"Cargo.lock", b"build.rs"}
           for path in paths):
        return [mac, linux]
    return [mac]


def main(lint=False):
    paths = []
    try:
        # With rename detection disabled, a move reports both its old and new paths.
        result = subprocess.run(
            [
                "git", "diff", "--name-only", "-z", "--no-renames", "--no-relative",
                "--ignore-submodules=none", "HEAD^", "HEAD", "--",
            ],
            check=True,
            capture_output=True,
        )
        risky = diff_contains_risky_paths(result.stdout)
        paths = result.stdout.split(b"\0")
    except (OSError, subprocess.CalledProcessError, ValueError):
        print("Could not classify the commit diff. Selecting the full macOS build.", file=sys.stderr)
        risky = True
    if lint:
        print(json.dumps(lint_runners(os.getenv("GITHUB_EVENT_NAME"), os.getenv("FULL_BUILD") == "true",
                                     risky, paths)))
    else:
        print("true" if risky else "false")


if __name__ == "__main__":
    main(lint=sys.argv[1:] == ["--lint-runners"])
