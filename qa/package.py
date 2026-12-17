# SPDX-License-Identifier: GPL-3.0-only
"""Collect the Sheep build and its runtime dependencies for Tart."""
from pathlib import Path
import os
import fcntl
import shutil
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
BUILD = ROOT / "build/qa"


def output(*args):
    return subprocess.check_output(args, text=True).strip()


def package(destination, *, accounts=False, game=False, sdl_probe=False):
    destination.mkdir(parents=True, exist_ok=False)
    if accounts:
        from ax import build_ax
        # Keep signing, verification and copying of the shared helper together.
        with (BUILD / ".ax-build.lock").open("a") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            build_ax(BUILD, destination)
    brew = Path(output("brew", "--prefix"))
    qt = brew / "opt/qtbase"
    plugins = Path(output(qt / "bin/qtpaths", "--query", "QT_INSTALL_PLUGINS"))
    libs = destination / "lib"
    libs.mkdir()
    pending = []
    if sdl_probe:
        sdl = brew / "opt/sdl3/lib/libSDL3.0.dylib"
        if not sdl.is_file():
            raise RuntimeError("Missing the trusted Homebrew SDL3 library for the guest probe")
        shutil.copy2(sdl, destination / "qa-sdl.dylib")
    if game:
        if os.environ.get("SHEEP_QA_SOFTWARE_GL") == "1":
            # Only the disposable game instances opt into this local build.
            glfw = BUILD / "glfw-soft/src/libglfw.3.5.dylib"
            if not glfw.is_file() or glfw.is_symlink():
                raise RuntimeError("Missing trusted QA software GLFW build")
            shutil.copy2(glfw, destination / "qa-software-glfw.dylib")
        # Match the disposable 1.20.1 client. Build only from the trusted local
        # toolchain, never copy a user Java directory or its configuration.
        jdk = brew / "opt/openjdk@17/libexec/openjdk.jdk/Contents/Home"
        runtime = destination / "java17"
        subprocess.run([jdk / "bin/jlink", "--add-modules", "ALL-MODULE-PATH",
                        "--no-header-files", "--no-man-pages", "--strip-debug",
                        "--output", runtime], check=True)
        # Include Homebrew's native font and image dependencies. jlink already
        # supplies the JVM, JLI and the other internal @rpath libraries.
        pending.extend((runtime / "lib").rglob("*.dylib"))
    sheep_build = BUILD / ("account-sheep" if accounts else "sheep")
    bundle = destination / "SheepLauncher.app"
    shutil.copytree(sheep_build / bundle.name, bundle, symlinks=True)
    pending.extend(file for file in (bundle / "Contents/MacOS").iterdir() if file.is_file())
    if accounts:
        cache = (sheep_build / "CMakeCache.txt").read_text()
        if not re.search(r"^Launcher_MSA_CLIENT_ID:STRING=[a-fA-F0-9-]{36}$", cache, re.M):
            raise RuntimeError("Build the registered app with qa/build-sheep.sh --accounts")
    for pattern in ["platforms/libqcocoa.dylib", "platforms/libqoffscreen.dylib",
                    "styles/*.dylib", "imageformats/*.dylib", "tls/libqsecuretransportbackend.dylib"]:
        for src in plugins.glob(pattern):
            dest = destination / "plugins" / src.relative_to(plugins)
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(src, dest)
            pending.append(src)
    for platform in ("cocoa", "offscreen"):
        if not (destination / f"plugins/platforms/libq{platform}.dylib").is_file():
            raise RuntimeError(f"Qt {platform} platform plugin missing")
    # Preserve signed binaries. The guest sets DYLD_* only for Sheep and its children.
    seen = set()
    while pending:
        binary = pending.pop()
        for line in output("otool", "-L", binary).splitlines()[1:]:
            path = line.strip().split(" (compatibility version")[0]
            if game and binary.is_relative_to(runtime) and (
                    path.startswith("@rpath/") or Path(path).name == binary.name):
                continue
            if path.startswith(("/System/", "/usr/lib/")) or path in seen:
                continue
            seen.add(path)
            if path.startswith("@loader_path/"):
                path = str(binary.parent / path.removeprefix("@loader_path/"))
            if path.startswith("@rpath/"):
                suffix = path.removeprefix("@rpath/")
                path = str(next((d / suffix for d in [binary.parent, qt / "lib", brew / "lib"]
                                 if (d / suffix).is_file()), path))
            src = Path(path)
            if not src.is_file() or not src.resolve().is_relative_to(brew):
                raise ValueError(f"Unresolved dependency {src} in {binary}")
            if ".framework/" in path:
                framework = next(parent for parent in src.parents if parent.suffix == ".framework")
                dest = libs / framework.name
                if dest.exists():
                    continue
                shutil.copytree(framework, dest, symlinks=True,
                                ignore=shutil.ignore_patterns("Headers", "Modules", "*.prl"))
            else:
                dest = libs / src.name
                if dest.exists():
                    continue
                shutil.copy2(src, dest)
            pending.append(src)
    allowed = {"SheepLauncher.app", "SheepAX.app"} if accounts else {"SheepLauncher.app"}
    if {item.name for item in destination.glob("*.app")} != allowed:
        raise RuntimeError("Unexpected application in the guest payload")
    for item in destination.rglob("*"):
        if item.name.lower() in {"prismlauncher", "prismlauncher.app"}:
            raise RuntimeError("Unexpected launcher in Sheep payload")
        if item.is_symlink() and not item.resolve().is_relative_to(destination.resolve()):
            raise ValueError(f"External symlink in guest payload: {item}")
    shutil.copy2(ROOT / "qa/guest.sh", destination / "guest.sh")


if __name__ == "__main__":
    package(Path(sys.argv[1]))
