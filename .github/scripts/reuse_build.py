"""Find a verified bundle from the exact PR merge tree, or build again."""
import json
import os
import subprocess
import sys


def api(path):
    return json.loads(subprocess.check_output(
        ["gh", "api", f"repos/{os.environ['GITHUB_REPOSITORY']}/actions/{path}"],
        timeout=10, stderr=subprocess.DEVNULL,
    ))


def verified_run(parents, base, tree):
    # Only a single two-parent merge can reuse PR evidence.
    if len(parents) != 2 or parents[0] != base:
        return None
    runs = api(f"workflows/ci.yml/runs?event=pull_request&status=success&head_sha={parents[1]}&per_page=3")
    for run in runs["workflow_runs"]:
        if run["head_repository"]["full_name"] != os.environ["GITHUB_REPOSITORY"]:
            continue
        run_id = int(run["id"])
        jobs = api(f"runs/{run_id}/jobs")["jobs"]
        for job in jobs:
            if job["name"] == f"macOS build ({base} {tree})" and job["conclusion"] == "success":
                return run_id
    return None


if __name__ == "__main__":
    try:
        parents = subprocess.check_output(["git", "show", "-s", "--format=%P"], text=True).split()
        result = verified_run(parents, os.environ["BASE_SHA"], os.environ["TREE"])
        if result:
            print(f"reused={result}")
    except (OSError, subprocess.SubprocessError, ValueError, TypeError, KeyError):
        print("Could not verify a previous build. Building again.", file=sys.stderr)
