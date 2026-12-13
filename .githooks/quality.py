"""Shared Git diff and LLVM helpers for Sheep's local hooks."""
import os
from pathlib import Path
import re
import shutil
import subprocess


CPP = {".cpp", ".cc", ".cxx", ".h", ".hpp", ".hh", ".hxx", ".mm"}
WORKSPACE = Path("launcher/minecraft-workspace")


def git(*args):
    return subprocess.check_output(["git", *args])


def llvm(tool):
    found = shutil.which(tool)
    if found:
        return found
    if shutil.which("brew"):
        prefix = subprocess.check_output(["brew", "--prefix", "llvm"], text=True).strip()
        binary = Path(prefix) / "bin" / tool
        if binary.is_file():
            return str(binary)
    raise SystemExit(f"Missing {tool}. Install LLVM with brew install llvm.")


def changes(*refs):
    options = ["diff", "--no-ext-diff", "--no-textconv", "--no-color", "--no-renames",
               "--diff-filter=AMT", *refs]
    for raw in git(*options, "--name-only", "-z", "--").split(b"\0"):
        if not raw:
            continue
        path = Path(os.fsdecode(raw))
        if WORKSPACE in path.parents:
            if path.suffix != ".rs" and path.name not in ("Cargo.toml", "Cargo.lock"):
                continue
        elif path.suffix not in CPP:
            continue
        diff = git(*options, "-U0", "--", str(path))
        spans = []
        for start, count in re.findall(rb"^@@ -[0-9,]+ \+(\d+)(?:,(\d+))? @@", diff, re.M):
            size = int(count or 1)
            if size:
                spans.append([int(start), int(start) + size - 1])
        yield path, spans


def check_index():
    diff = git("diff", "--cached", "--no-color", "--no-ext-diff", "--no-textconv")
    private = rb"/(?:Users|private/var)/|\.ts\.net|ses_[A-Za-z0-9]{20}"
    if re.search(private, diff):
        raise SystemExit("Commit blocked. Review staged changes privately for local identifiers.")
    if subprocess.run(["git", "diff", "--cached", "--check"], stdout=subprocess.DEVNULL).returncode:
        raise SystemExit("Commit blocked. Check staged whitespace and conflict markers.")
    for path, spans in changes("--cached"):
        if path.suffix == ".rs":
            command = ["rustfmt", "--edition", "2024", "--config", "skip_children=true", "--emit", "stdout"]
        elif path.suffix in CPP and spans:
            command = [llvm("clang-format"), "--dry-run", "--Werror", f"--assume-filename={path}"]
            command.extend(f"--lines={a}:{b}" for a, b in spans)
        else:
            continue
        data = git("cat-file", "blob", f":{path}")
        result = subprocess.run(command, input=data, capture_output=True)
        if result.returncode or (path.suffix == ".rs" and result.stdout != data):
            raise SystemExit(f"Check the staged formatting of {path} with {Path(command[0]).name}.")
