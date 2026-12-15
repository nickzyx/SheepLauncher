"""Reuse successful macOS checks from the exact PR merge tree."""
import json
import os
import subprocess
import sys

from build_risk import MACOS


def api(path):
    return json.loads(subprocess.check_output(
        ["gh", "api", f"repos/{os.environ['GITHUB_REPOSITORY']}/actions/{path}"],
        timeout=10, stderr=subprocess.DEVNULL,
    ))


def verified_checks(parents, base, tree, selected):
    # Only a single two-parent merge can reuse PR evidence.
    if not selected or len(parents) != 2 or parents[0] != base:
        return {}
    names = {
        "build": f"macOS build ({base} {tree})",
        "clippy": f"Clippy ({MACOS}, {base} {tree})",
        "tidy": f"clang-tidy ({MACOS}, {base} {tree})",
    }
    remaining = {names[check]: check for check in selected}
    evidence = {}
    head = parents[1]
    runs = api(f"workflows/ci.yml/runs?event=pull_request&status=success&head_sha={head}&per_page=3")
    for run in runs["workflow_runs"]:
        if (run["event"] != "pull_request" or run["status"] != "completed"
                or run["conclusion"] != "success" or run["head_sha"] != head
                or (run["head_repository"] or {}).get("full_name") != os.environ["GITHUB_REPOSITORY"]):
            continue
        run_id, attempt = run["id"], run["run_attempt"]
        if type(run_id) is not int or run_id <= 0 or type(attempt) is not int or attempt <= 0:
            raise ValueError("invalid workflow run identity")
        jobs = api(f"runs/{run_id}/attempts/{attempt}/jobs?per_page=100")["jobs"]
        for job in jobs:
            name = job["name"]
            if (name in remaining and job["run_id"] == run_id
                    and job["status"] == "completed" and job["conclusion"] == "success"
                    and job["labels"] == [MACOS]):
                evidence[remaining.pop(name)] = run_id
        if not remaining:
            break
    return evidence


def main():
    runners = {check: json.loads(os.environ[check.upper()]) for check in ("clippy", "tidy")}
    selected = [check for check, matrix in runners.items() if MACOS in matrix]
    if os.environ["BUILD"] == "true":
        selected.append("build")

    evidence = {}
    if selected:
        try:
            parents = subprocess.check_output(["git", "show", "-s", "--format=%P"], text=True).split()
            evidence = verified_checks(parents, os.environ["BASE_SHA"], os.environ["TREE"], selected)
        except (OSError, subprocess.SubprocessError, ValueError, TypeError, KeyError, AttributeError):
            print("Could not verify previous PR checks. Running the selected checks.", file=sys.stderr)

    for check, matrix in runners.items():
        remaining = [runner for runner in matrix if runner != MACOS] if check in evidence else matrix
        print(f"{check}={json.dumps(remaining, separators=(',', ':'))}")
    for check, run_id in evidence.items():
        print(f"{check}_reused={run_id}")


if __name__ == "__main__":
    main()
