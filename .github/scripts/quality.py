"""Run the Sheep quality checks against the checked-out GitHub event diff."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

from workspace_comments import comment_line


CPP = {".cpp", ".cc", ".cxx", ".h", ".hpp", ".hh", ".hxx", ".mm"}
WORKSPACE = Path("launcher/minecraft-workspace")


def git(*args):
    return subprocess.check_output(["git", *args])


def changes(base):
    options = ["diff", "--no-ext-diff", "--no-textconv", "--no-color", "--no-renames",
               "--diff-filter=AMT", base, "HEAD"]
    for raw in git(*options, "--name-only", "-z", "--").split(b"\0"):
        if not raw:
            continue
        path = Path(os.fsdecode(raw))
        if WORKSPACE not in path.parents and path.suffix not in CPP:
            continue
        if not is_cpp(path) and path.suffix != ".rs":
            yield path, []
            continue
        diff = git(*options, "-U0", "--", ":(literal)" + str(path))
        spans = []
        for start, count in re.findall(rb"^@@ -[0-9,]+ \+(\d+)(?:,(\d+))? @@", diff, re.M):
            size = int(count or 1)
            if size:
                spans.append([int(start), int(start) + size - 1])
        yield path, spans


def is_cpp(path):
    # Native GPUI headers are built by Cargo, outside the CMake compilation database.
    return WORKSPACE not in path.parents and path.suffix in CPP


def source_checks(base):
    diff = git("diff", "--no-color", "--no-ext-diff", "--no-textconv", base, "HEAD")
    private = rb"/(?:Users|private/var)/|\.ts\.net|ses_[A-Za-z0-9]{20}"
    if re.search(private, diff):
        raise SystemExit("Potential private identifier in the diff. Inspect the changes privately.")
    if subprocess.run(["git", "diff", "--check", base, "HEAD"], stdout=subprocess.DEVNULL).returncode:
        raise SystemExit("Check whitespace and conflict markers with git diff --check.")
    for path, spans in changes(base):
        data = git("cat-file", "blob", f"HEAD:{path}")
        if WORKSPACE in path.parents:
            line = comment_line(path, data)
            if line:
                raise SystemExit(f"Workspace comment in {path!s} at line {line}.")
        if path.suffix == ".rs":
            command = ["rustfmt", "--edition", "2024", "--config", "skip_children=true", "--emit", "stdout"]
        elif is_cpp(path) and spans:
            command = ["clang-format", "--dry-run", "--Werror", f"--assume-filename={path}"]
            command.extend(f"--lines={a}:{b}" for a, b in spans)
        else:
            continue
        result = subprocess.run(command, input=data, capture_output=True)
        if result.returncode or (path.suffix == ".rs" and result.stdout != data):
            raise SystemExit(f"Check the formatting of {path} with {command[0]}.")


def clippy(rust):
    # Keep existing warnings outside this diff from blocking unrelated changes.
    command = ["cargo", "clippy", "--locked", "--manifest-path", str(WORKSPACE / "Cargo.toml"),
               "--message-format=json"]
    env = os.environ.copy()
    build = Path(env.get("SHEEP_BUILD_DIR", "build/sheep"))
    env.setdefault("CARGO_TARGET_DIR", str((build / "cargo").resolve()))
    result = subprocess.run(command, stdout=subprocess.PIPE, text=True, env=env)
    failed = result.returncode != 0
    for line in result.stdout.splitlines():
        event = json.loads(line)
        if event.get("reason") != "compiler-message":
            continue
        message = event["message"]
        if message["level"] == "error" or any(
            span["is_primary"] and any(a <= span["line_end"] and b >= span["line_start"]
                                      for a, b in rust.get(WORKSPACE / span["file_name"], []))
            for span in message["spans"]
        ):
            print(message["rendered"], file=sys.stderr)
            failed = True
    if failed:
        raise SystemExit("Clippy failed. Fix the diagnostics on the changed lines.")


def tidy(cpp):
    build = Path(os.getenv("SHEEP_BUILD_DIR", "build/sheep"))
    database = build / "compile_commands.json"
    if not database.is_file():
        raise SystemExit("Build sheep-backend with Ninja first or set SHEEP_BUILD_DIR.")
    entries = json.loads(database.read_text())
    # Homebrew LLVM cannot load Apple Clang's PCH. Retain the textual header include.
    for entry in entries:
        if "command" in entry:
            entry["command"] = re.sub(r'-Xclang -include-pch -Xclang ("[^"]*"|\S+) ', '',
                                      entry["command"])
    with tempfile.TemporaryDirectory() as directory:
        (Path(directory) / database.name).write_text(json.dumps(entries))
        for path, spans in cpp.items():
            lines = json.dumps([{"name": str(path), "lines": spans}])
            subprocess.run(["clang-tidy", "-p", directory, "--quiet", "--warnings-as-errors=*",
                            "--line-filter=" + lines, str(path)], check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("check", choices=("source", "clippy", "tidy"))
    args = parser.parse_args()
    # A PR checkout is GitHub's merge commit. Compare it to the target branch.
    base = os.environ.get("BASE_SHA", "")
    if not base.strip("0"):
        base = git("rev-parse", "HEAD^").decode().strip()
    if args.check == "source":
        source_checks(base)
    elif args.check == "clippy":
        rust = {p: lines for p, lines in changes(base)
                if p.suffix == ".rs" or p.name in ("Cargo.toml", "Cargo.lock")}
        if rust:
            clippy(rust)
        else:
            print("No Rust changes.")
    else:
        cpp = {p: lines for p, lines in changes(base) if is_cpp(p) and lines}
        if cpp:
            tidy(cpp)
        else:
            print("No changed C++ lines.")


if __name__ == "__main__":
    main()
