"""Reuse successful macOS checks from the exact PR merge tree."""
import json
import os
import re
import subprocess
import sys

from build_risk import MACOS


def api(path):
    return json.loads(subprocess.check_output(
        ["gh", "api", f"repos/{os.environ['GITHUB_REPOSITORY']}/{path}"],
        timeout=10, stderr=subprocess.DEVNULL,
    ))


def squash_head(commit):
    # A commit message is not evidence that GitHub merged a PR.
    repo = os.environ["GITHUB_REPOSITORY"]
    pulls = api(f"commits/{commit}/pulls")
    if not isinstance(pulls, list) or len(pulls) != 1:
        return None
    pr = pulls[0]
    if (pr["state"] != "closed" or not pr["merged_at"] or pr["merge_commit_sha"] != commit
            or pr["base"]["ref"] != "main" or pr["base"]["repo"]["full_name"] != repo
            or (pr["head"]["repo"] or {}).get("full_name") != repo):
        return None
    head = pr["head"]["sha"]
    return head if re.fullmatch("[0-9a-f]{40}", head) else None


def verified_checks(parents, base, tree, selected):
    if not selected or len(parents) not in (1, 2) or parents[0] != base:
        return {}
    if len(parents) == 1:
        commit = os.environ.get("GITHUB_SHA", "")
        if not re.fullmatch("[0-9a-f]{40}", commit):
            return {}
        head = squash_head(commit)
        if not head:
            return {}
    else:
        head = parents[1]
    names = {
        "build": f"macOS build ({base} {tree})",
        "clippy": f"Clippy ({MACOS}, {base} {tree})",
        "tidy": f"clang-tidy ({MACOS}, {base} {tree})",
    }
    remaining = {names[check]: check for check in selected}
    evidence = {}
    runs = api(f"actions/workflows/ci.yml/runs?event=pull_request&status=success&head_sha={head}&per_page=3")
    for run in runs["workflow_runs"]:
        if (run["event"] != "pull_request" or run["status"] != "completed"
                or run["conclusion"] != "success" or run["head_sha"] != head
                or (run["head_repository"] or {}).get("full_name") != os.environ["GITHUB_REPOSITORY"]):
            continue
        run_id, attempt = run["id"], run["run_attempt"]
        if type(run_id) is not int or run_id <= 0 or type(attempt) is not int or attempt <= 0:
            raise ValueError("invalid workflow run identity")
        jobs = api(f"actions/runs/{run_id}/attempts/{attempt}/jobs?per_page=100")["jobs"]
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
        except (OSError, subprocess.SubprocessError, ValueError, TypeError, KeyError, AttributeError, IndexError):
            print("Could not verify previous PR checks. Running the selected checks.", file=sys.stderr)

    for check, matrix in runners.items():
        remaining = [runner for runner in matrix if runner != MACOS] if check in evidence else matrix
        print(f"{check}={json.dumps(remaining, separators=(',', ':'))}")
    for check, run_id in evidence.items():
        print(f"{check}_reused={run_id}")


if __name__ == "__main__":
    main()
