"""Run the Sheep quality checks against a GitHub event or local PR diff."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys

from build_risk import changed_paths, select_plan
from workspace_comments import comment_line


CPP = {".cpp", ".cc", ".cxx", ".h", ".hpp", ".hh", ".hxx", ".mm"}
SHEEP = Path("launcher/sheep")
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


def llvm_tool(name, *, local):
    if not local:
        return name
    executable = shutil.which(name)
    if executable:
        return executable
    brew = shutil.which("brew")
    if brew:
        prefix = subprocess.run([brew, "--prefix", "llvm"], capture_output=True)
        if prefix.returncode == 0 and prefix.stdout.strip():
            executable = shutil.which(str(Path(os.fsdecode(prefix.stdout.strip())) / "bin" / name))
            if executable:
                return executable
    raise SystemExit(f"Install {name} or Homebrew LLVM before running the local lint checks.")


def source_checks(base, *, local=False):
    options = ["diff", "--no-color", "--no-ext-diff", "--no-textconv", "--find-renames", base, "HEAD"]
    # Use a distinct addition marker so patch headers cannot be mistaken for added lines.
    diff = git(*options, "--output-indicator-new=>", "--unified=0", "--")
    paths = git(*options, "--diff-filter=ACR", "--name-only", "-z", "--").split(b"\0")
    private = re.compile(rb"/(?:Users|private/var)/|\.ts\.net|ses_[A-Za-z0-9]{20}")
    if (any(private.search(line) for line in diff.split(b"\n") if line.startswith(b">"))
            or any(private.search(b"/" + path) for path in paths)):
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
            command = [llvm_tool("clang-format", local=local), "--dry-run", "--Werror", f"--assume-filename={path}"]
            command.extend(f"--lines={a}:{b}" for a, b in spans)
        else:
            continue
        result = subprocess.run(command, input=data, capture_output=True)
        if result.returncode or (path.suffix == ".rs" and result.stdout != data):
            raise SystemExit(f"Check the formatting of {path} with {command[0]}.")


def tidy_checks(base, *, local=False):
    build = Path(os.getenv("SHEEP_BUILD_DIR", "build/sheep"))
    candidates = []
    for path, spans in changes(base):
        if not is_cpp(path):
            continue
        if SHEEP in path.parents:
            if local:
                candidates.append((path, "--header-filter=.*/launcher/sheep/.*"))
        elif spans:
            lines = json.dumps([{"name": str(path), "lines": spans}])
            candidates.append((path, "--line-filter=" + lines))
    if not candidates:
        return
    if local and not (build / "compile_commands.json").is_file():
        raise SystemExit("Prepare a CMake compilation database in build/sheep or set SHEEP_BUILD_DIR.")
    tool = llvm_tool("clang-tidy", local=local)

    def check(candidate):
        path, scope = candidate
        command = [tool, "-p", str(build), "--quiet", "--warnings-as-errors=*", scope, str(path)]
        if Path("libraries/LocalPeer") in path.parents:
            command.insert(1, "--config-file=.clang-tidy")
        if not local:
            subprocess.run(command, check=True)
            return
        result = subprocess.run(command, stderr=subprocess.PIPE)
        if (b"Compile command not found." in result.stderr
                or b"Error while trying to load a compilation database" in result.stderr):
            raise SystemExit(f"clang-tidy could not load a compile command for {path}. Refresh the compilation database.")
        sys.stderr.buffer.write(result.stderr)
        result.check_returncode()

    if local or len(candidates) == 1:
        for candidate in candidates:
            check(candidate)
    else:
        # Match the workflow's parallelism for full Sheep translation units.
        with ThreadPoolExecutor(max_workers=3) as pool:
            # Consume every result so a nonzero exit fails the job.
            list(pool.map(check, candidates))


def local_lint(target):
    if git("rev-parse", "--show-prefix").strip():
        raise SystemExit("Run the local lint checks from the repository root.")
    try:
        target_commit = git("rev-parse", "--verify", "--end-of-options", f"{target}^{{commit}}").decode().strip()
        base = git("merge-base", target_commit, "HEAD").decode().strip()
    except subprocess.CalledProcessError:
        raise SystemExit("Could not find a merge base with the given PR target.") from None
    if git("status", "--porcelain", "-z", "--untracked-files=no", "--ignore-submodules=untracked"):
        raise SystemExit("Commit or stash tracked changes before running the local lint checks.")
    source_checks(base, local=True)
    tidy_checks(base, local=True)
    if not select_plan("pull_request", changed_paths(base)).clippy:
        return
    command = ["cargo", "clippy", "--locked", "--manifest-path", str(WORKSPACE / "Cargo.toml")]
    if sys.platform == "linux":
        command.extend(["--features", "linux-lint"])
    subprocess.run([*command, "--", "-D", "warnings"], check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("check", choices=("source", "tidy-shared", "lint"))
    parser.add_argument("--base", metavar="REF", help="target branch or commit for local lint")
    args = parser.parse_args()
    if args.check == "lint":
        if not args.base:
            parser.error("lint requires --base REF")
        local_lint(args.base)
        return
    if args.base is not None:
        parser.error("--base applies only to lint")
    # A PR checkout is GitHub's merge commit. Compare it to the target branch.
    base = os.environ.get("BASE_SHA", "")
    if not base.strip("0"):
        base = git("rev-parse", "HEAD^").decode().strip()
    if args.check == "source":
        source_checks(base)
    else:
        tidy_checks(base)


if __name__ == "__main__":
    main()
