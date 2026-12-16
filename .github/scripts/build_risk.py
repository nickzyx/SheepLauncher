#!/usr/bin/env python3
"""Select the macOS build and lint runners for a CI event."""

import argparse
import json
import os
import subprocess
import sys
from dataclasses import dataclass
from enum import Enum, auto


MACOS = "macos-26"
LINUX = "ubuntu-26.04"
WORKSPACE = b"launcher/minecraft-workspace/"
CI_DIRECTORIES = (b".github/actions/", b".github/scripts/", b".github/workflows/")
BUILD_FILENAMES = {
    b".gitmodules",
    b"CMakeLists.txt",
    b"CMakePresets.json",
    b"CMakeUserPresets.json",
    b"GNUmakefile",
    b"Makefile",
    b"flake.lock",
    b"vcpkg-configuration.json",
    b"vcpkg.json",
}
DUAL_PLATFORM_FILENAMES = {
    b".clang-tidy",
    b"Cargo.lock",
    b"Cargo.toml",
    b"build.rs",
    b"rust-toolchain",
    b"rust-toolchain.toml",
}
CPP_SUFFIXES = (b".c", b".cc", b".cpp", b".cxx", b".h", b".hh", b".hpp", b".hxx", b".inc")
BUILD_SUFFIXES = (
    b".cmake", b".cmake.in", b".nix", b".sh", b".entitlements", b".plist", b".plist.in",
    b".pbxproj", b".xcconfig",
)
RUST_INTEGRATION_FILENAMES = {b"bridge.rs", b"ffi.rs", b"macos.rs", b"protocol.rs"}
RUST_INTEGRATION_PATHS = {
    b"src/backend.rs",
    b"src/client.rs",
    b"src/launch.rs",
    b"src/main.rs",
    b"src/workspace/account_window/login.rs",
    b"src/workspace/sheep.rs",
}
RUST_INTEGRATION_DIRECTORIES = (b"src/backend/", b"src/launch/")
RUST_INTEGRATION_SUFFIXES = (
    b".m", b".mm", b".swift", b".metal", b"_bridge.rs", b"_ffi.rs", b"_protocol.rs",
)
RUST_INTEGRATION_COMPONENTS = {b"bridge", b"ffi", b"macos", b"protocol"}
RUST_ASSET_DIRECTORIES = (b"examples/themes/", b"resources/", b"src/icons/")
RUST_ASSET_SUFFIXES = (b".gif", b".ico", b".jpeg", b".jpg", b".json", b".png", b".svg", b".webp")


class Change(Enum):
    DOCS = auto()
    QA_SCENARIO = auto()
    RUST = auto()
    RUST_INTEGRATION = auto()
    CPP = auto()
    BUILD = auto()
    DUAL_PLATFORM = auto()


@dataclass(frozen=True)
class Plan:
    build: bool = False
    clippy: tuple[str, ...] = ()
    tidy: tuple[str, ...] = ()


def classify_path(path):
    components = path.split(b"/")
    filename = components[-1]
    directories = components[:-1]

    if path.endswith((b".md", b".rst", b".adoc")) or filename in {b"LICENSE", b"COPYING"}:
        return Change.DOCS
    if path.startswith(b"qa/scenarios/") and path.endswith(b".py"):
        return Change.QA_SCENARIO
    if (path.startswith(CI_DIRECTORIES) or filename in DUAL_PLATFORM_FILENAMES
            or b".cargo" in directories):
        return Change.DUAL_PLATFORM
    if (filename in BUILD_FILENAMES or path.endswith(BUILD_SUFFIXES)
            or path == b"launcher/Launcher.in" or b"packaging" in directories
            or any(directory.endswith(b".xcodeproj") for directory in directories)):
        return Change.BUILD
    if path.startswith(WORKSPACE):
        relative = path[len(WORKSPACE):]
        if (relative in RUST_INTEGRATION_PATHS
                or relative.startswith(RUST_INTEGRATION_DIRECTORIES)
                or filename in RUST_INTEGRATION_FILENAMES
                or path.endswith(RUST_INTEGRATION_SUFFIXES + CPP_SUFFIXES)
                or RUST_INTEGRATION_COMPONENTS.intersection(directories)):
            return Change.RUST_INTEGRATION
        if path.endswith(b".rs") or (
            relative.startswith(RUST_ASSET_DIRECTORIES) and path.endswith(RUST_ASSET_SUFFIXES)
        ):
            return Change.RUST
    if path.endswith(CPP_SUFFIXES + (b".m", b".mm")):
        return Change.CPP
    return Change.BUILD  # Unknown paths receive all macOS checks.


def changed_paths(base):
    if not base:
        raise ValueError("missing Git diff base")
    # A move reports both its old and new paths with rename detection disabled.
    result = subprocess.run(
        [
            "git", "diff", "--name-only", "-z", "--no-renames", "--no-relative",
            "--ignore-submodules=none", base, "HEAD", "--",
        ],
        check=True,
        capture_output=True,
    )
    if not result.stdout:
        return []
    *paths, end = result.stdout.split(b"\0")
    if end or b"" in paths:
        raise ValueError("invalid NUL-delimited Git output")
    return paths


def select_plan(event, paths, *, full_build=False, draft=False):
    if event == "pull_request" and draft and not full_build:
        return Plan()
    if event not in {"pull_request", "push"} or paths is None:
        return Plan(build=True, clippy=(MACOS,), tidy=(MACOS,))

    changes = {classify_path(path) for path in paths} - {Change.DOCS, Change.QA_SCENARIO}
    if event == "pull_request" and Change.DUAL_PLATFORM in changes:
        return Plan(build=True, clippy=(MACOS, LINUX), tidy=(MACOS, LINUX))
    if full_build or Change.BUILD in changes or Change.DUAL_PLATFORM in changes:
        return Plan(build=True, clippy=(MACOS,), tidy=(MACOS,))

    integration = Change.RUST_INTEGRATION in changes
    cpp = Change.CPP in changes
    build = integration or cpp or (event == "push" and bool(changes))
    clippy = ()
    if integration or Change.RUST in changes:
        clippy = (MACOS,) if event == "push" or integration else (LINUX,)
    return Plan(build=build, clippy=clippy, tidy=(MACOS,) if cpp else ())


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--plan", action="store_true", required=True)
    parser.parse_args(argv)

    event = os.getenv("GITHUB_EVENT_NAME")
    full_build = os.getenv("FULL_BUILD") == "true"
    draft = os.getenv("DRAFT") == "true"
    paths = None
    if event == "push" or (event == "pull_request" and (not draft or full_build)):
        base = os.getenv("BASE_SHA", "HEAD^" if event == "pull_request" else "")
        try:
            paths = changed_paths(base)
        except (OSError, subprocess.CalledProcessError, ValueError):
            print("Could not classify the commit diff. Selecting all macOS checks.", file=sys.stderr)

    plan = select_plan(event, paths, full_build=full_build, draft=draft)
    print(f"build={str(plan.build).lower()}")
    print(f"clippy={json.dumps(plan.clippy, separators=(',', ':'))}")
    print(f"tidy={json.dumps(plan.tidy, separators=(',', ':'))}")


if __name__ == "__main__":
    main()
