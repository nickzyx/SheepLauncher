"""Choose the full macOS jobs and the base for changed-line checks."""
import os
import subprocess


def plan(event, sha, repository, before):
    if event != "schedule":
        return event == "workflow_dispatch", before or "HEAD^"

    # Only successful scheduled runs establish coverage. PR and cache jobs
    # can succeed on the same commit without ever building the bundle.
    try:
        last = subprocess.check_output([
            "gh", "api", f"repos/{repository}/actions/workflows/ci.yml/runs"
            "?event=schedule&status=success&per_page=1",
            "--jq", '.workflow_runs[0].head_sha // empty',
        ], text=True).strip()
    except (OSError, subprocess.CalledProcessError):
        last = ""
    if last == sha:
        return False, "HEAD^"
    if last and subprocess.run(["git", "merge-base", "--is-ancestor", last, "HEAD"]).returncode == 0:
        return True, last
    return True, "HEAD^"


if __name__ == "__main__":
    full, base = plan(os.environ["GITHUB_EVENT_NAME"], os.environ["GITHUB_SHA"],
                      os.environ["GITHUB_REPOSITORY"], os.getenv("BEFORE"))
    print(f"full={str(full).lower()}")
    print(f"base={base}")
