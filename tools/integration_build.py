#!/usr/bin/env python3
"""Combine trusted local commits for a Sheep preview without moving any Git refs."""
import argparse
import fcntl
import json
import os
from pathlib import Path
import subprocess
import sys


def git(*args, env=None, cwd=None):
    return subprocess.check_output(["git", *args], env=env, cwd=cwd, text=True).strip()


def commit(ref):
    return git("rev-parse", "--verify", "--end-of-options", f"{ref}^{{commit}}")


def combine(base, topics, staged):
    base = commit(base)
    tree = git("rev-parse", base + "^{tree}")
    if staged:
        if commit("HEAD") != base or git("write-tree") != staged:
            raise SystemExit("Expected the integration HEAD and reviewed index tree. Check both again.")
        tree = staged
    inputs = []
    for topic in topics:
        starting, sep, tip = topic.partition("..")
        head = commit(tip if sep else topic)
        if sep:
            ancestor = commit(starting)
            subprocess.run(["git", "merge-base", "--is-ancestor", ancestor, head], check=True)
        else:
            ancestor = git("merge-base", base, head)
        result = subprocess.run(
            ["git", "merge-tree", "--write-tree", "--name-only", "--no-messages",
             "--merge-base=" + ancestor, tree, head], text=True, stdout=subprocess.PIPE)
        if result.returncode:
            files = result.stdout.splitlines()[1:]
            raise SystemExit(f"Cannot combine {topic}. Resolve separately and retry. " + ", ".join(files))
        tree = result.stdout.strip()
        inputs.append({"from": ancestor, "to": head})
    return {"base": base, "staged": staged, "inputs": inputs, "tree": tree}


def materialize(cache, tree):
    # This index belongs only to the generated source directory. Never use the
    # developer's index for updates or run build tools with our Git overrides.
    src = cache / "src"
    src.mkdir(exist_ok=True)
    index = cache / "index"
    env = dict(os.environ, GIT_INDEX_FILE=str(index), GIT_WORK_TREE=str(src),
               GIT_DIR=git("rev-parse", "--absolute-git-dir"))
    def preview(*args):
        return git(*args, cwd=src, env=env)

    if not index.exists():
        if any(src.iterdir()):
            raise SystemExit("Refusing to initialize over existing preview files.")
        preview("read-tree", "--empty")
    if preview("ls-files", "--others", "-z"):
        raise SystemExit("Untracked files in preview source. Preserve them elsewhere before retrying.")
    try:
        preview("update-index", "--ignore-submodules", "--refresh")
    except subprocess.CalledProcessError:
        raise SystemExit("Could not refresh preview source. Check for local edits.") from None
    if preview("diff-files", "--name-only", "--ignore-submodules=all"):
        raise SystemExit("The generated preview has local edits. Preserve them before retrying.")
    previous = preview("write-tree")
    if previous != tree:
        preview("read-tree", "-m", "-u", previous, tree)
    if preview("write-tree") != tree:
        raise SystemExit("Preview checkout differs from the requested tree.")
    return src


def prepare_library(src, tree):
    path = Path("libraries/libnbtplusplus")
    pinned = git("rev-parse", f"{tree}:{path}")
    target = src / path
    if not (target / ".git").exists():
        if not (path / ".git").exists():
            raise SystemExit("Initialize libraries/libnbtplusplus in the integration worktree first.")
        git("clone", "--local", "--no-checkout", str(path.resolve()), str(target))
    elif git("status", "--porcelain", "--ignored", cwd=target):
        raise SystemExit("The preview dependency has local edits.")
    git("checkout", "--quiet", "--detach", pinned, cwd=target)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("topics", nargs="*", help="Local branch, SHA or already-included-SHA..new-SHA")
    parser.add_argument("--base", default="origin/main", help="Locally available base commit")
    parser.add_argument("--staged", metavar="TREE", help="Use reviewed integration index on top of --base HEAD")
    parser.add_argument("--plan", action="store_true", help="Check merges and show exact inputs without building")
    args = parser.parse_args()
    if not args.topics and not args.staged:
        parser.error("Supply local commits or a reviewed --staged tree")
    if git("rev-parse", "--show-prefix") or git("branch", "--show-current") != "integration":
        parser.error("Run at the root of the PR agent's local integration worktree")
    if git("for-each-ref", "--format=%(upstream)", "refs/heads/integration"):
        parser.error("integration must have no upstream")
    plan = combine(args.base, args.topics, args.staged)
    payload = json.dumps(plan, indent=2) + "\n"
    print(payload, flush=True)
    if args.plan:
        return
    cache = Path.cwd() / "build" / "integration"
    cache.mkdir(parents=True, exist_ok=True)
    with (cache / "lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        src = materialize(cache, plan["tree"])
        prepare_library(src, plan["tree"])
        subprocess.run(["bash", str(Path(__file__).resolve().with_name("integration_build.sh")),
                        str(src), str(cache)], check=True)
        (cache / "inputs.json").write_text(payload)
        print(cache / "SheepLauncher.app")


if __name__ == "__main__":
    try:
        main()
    except BlockingIOError:
        sys.exit("Another integration build is running.")
    except subprocess.CalledProcessError as exc:
        sys.exit(f"Integration failed in {exc.cmd[0]} (exit {exc.returncode}).")
