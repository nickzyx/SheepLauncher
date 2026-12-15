---
name: pull-request
description: Prepare, open, update or review SheepLauncher PRs against main. Use when starting a topic, receiving or sending a main merge notice, before committing or publishing feature and GUI work, addressing CI failures, or reporting PR readiness.
---

# SheepLauncher pull requests

Read [AGENTS.md](../../../AGENTS.md) in the checkout under review. Publication
and merging require authorization. Keep a local test build independent of both.

## Sync with main

Run this check in your own worktree before starting a task, before submitting
or updating a PR, and when the PR agent confirms a merge. Run each command
only if the previous one succeeded.

```sh
git status --short --branch
git fetch --no-tags --no-recurse-submodules origin refs/heads/main:refs/remotes/origin/main
main_sha=$(git rev-parse --verify refs/remotes/origin/main)
git rev-list --left-right --count HEAD..."$main_sha"
```

The counts are commits unique to the topic and to main, respectively.
A fetch updates the shared remote ref. Each worktree still has its own
HEAD and files. Ignore unrelated remote-tracking comparisons in the status
line when deciding whether main is current. If a fetch fails, report stale
state and retry before publishing. Never infer a merge from build approval.

- **On notification**, verify the announced main SHA is equal to or an
  ancestor of the fetched SHA with `git merge-base --is-ancestor`. If it
  is missing, stop and reconcile with the PR agent. Reply with the fetched
  SHA, topic, and status (current, updated, deferred or blocked).
- **Protect work first.** If there are edits, untracked work, an operation
  in progress, an unexpected branch or a diverged published topic, inspect
  and preserve it. Defer branch changes until a clean checkpoint. Never
  reset, auto-stash, force-push, or edit someone else's worktree.
- **Finished topic.** Confirm the PR actually merged, including squash
  merges, and check for subsequent unmerged work. Leave the completed
  branch intact. When assigned the next task, create a fresh owned topic
  with `git switch --no-track -c "$new_topic" "$main_sha"`. An idle
  agent only acknowledges the notice.
- **Active topic.** If the second count is zero, main is already included.
  If only the first count is zero, use `git merge --ff-only "$main_sha"`.
  If both counts are positive, inspect the incoming changes, then run
  `git merge --no-autostash --no-ff --no-commit "$main_sha"` on the owned
  topic. Resolve conflicts preserving both changes, escalate ambiguous
  behavior, and follow **Before every commit** below before committing the
  reviewed merge. Keep existing PR targets unchanged.
- **After updating**, verify `git merge-base --is-ancestor "$main_sha" HEAD`.
  Inspect the resulting PR diff. Rerun lint and affected verification on
  the updated build, including existing and new scenarios for changed
  features. Send the PR agent the updated topic SHA and any remaining gaps.
  If main advances again during verification, repeat the check before
  publication.

## Notify after merging (PR agent)

After a verified and authorized merge, confirm the PR state, base and
merge commit with `gh pr view "$number" --json state,baseRefName,mergeCommit`.
Require `MERGED` into `main`. Fetch main as above and confirm the returned
merge commit is reachable from the fetched SHA. Never announce a queued
merge or a merge into another topic as a main update.

Use the Rex skill to locate the current SheepLauncher session and the
`feat` and `gui` agent prompts. Confirm the targets before sending with
explicit session and block IDs. Leave occupied prompts and drafts intact.
Send both agents the PR numbers, full new main SHA and affected areas.
Ask each to run the sync check and acknowledge its status. Confirm replies,
retry unavailable recipients when possible, and report unacknowledged,
deferred or blocked updates to the user. Do not operate their branches.

## Scope and base

1. Work in your own topic worktree. Run the sync check above.
   Inspect `git diff --stat origin/main...HEAD`,
   the actual changes and `git log --oneline origin/main..HEAD`. Keep the
   PR focused on one outcome. Separate unrelated edits without discarding them.
2. Target `main`. If another topic is needed for testing, give both commit
   IDs to the PR agent. Do not import the combined tree into the PR.
   Leave existing PR bases intact unless the user requests a change.
3. For launcher changes, read [qa/README.md](../../../qa/README.md), map the
   feature in [qa/FEATURES.md](../../../qa/FEATURES.md) and inspect the pinned
   Prism code before implementation or testing. Outline inputs, actions,
   observations, persistence, cancellation, errors, deliberate differences
   and gaps. Reset affected checklist rows to `Not run` and validate with
   `python3 -B qa/checklist.py`. Preserve offline-only CurseForge ZIP support.

## Before every commit

Stage only intended paths. Review `git diff --cached --name-status`,
`git diff --cached --stat`, the full staged contents, binaries and proposed
message privately. Exclude credentials, identifying paths, machine details,
evidence, logs and handoff files. Run the exact final-index scan in AGENTS.md
with pipeline status checking. Git must exit 0 and rg must exit 1. Stop on
matches or errors, suppress matched text, correct privately, then repeat the
entire review after any index change. Give the reviewer a sanitized verdict.
Inspect outgoing history too. Stop before pushing if earlier commits contain
private material, even when the final diff is clean.

As soon as trusted commits are available, give the PR agent the local branch,
`git rev-parse HEAD`, dependencies, testing scope and known gaps. No push,
CI result or merge is needed for a preview. Never update or publish integration.

## Verification and publication

- From the clean topic root run `python3 -B .github/scripts/quality.py lint --base origin/main`.
  Follow [local setup](../../../README.md#local-linting). Fix failures and
  rerun. For tooling changes run the relevant script tests and validate workflow
  edits with actionlint. Report any verification you could not run.
- Use the exact worker, VM tester and reviewer configurations in AGENTS.md.
  Assign the tester and reviewer each other's IDs, the checkout, scope and
  verification instructions. Confirm the host build contains the changes.
  For launcher work, run the saved-session preflight and **all existing plus
  new affected scenarios together** on signed-in Sheep in Tart with `--record`.
  Repeat on the updated build after edits. Observe persistent outcomes and AX
  behavior. Preserve account permissions. Stop on missing sign-in. Never run
  the entire suite, test Prism or substitute demo mode.
- The reviewer checks the final-index review, scenario library and tester's
  direct report. Withhold verification for missing checks, failures or blocks.
  A combined preview or successful GitHub check cannot establish VM coverage.
- When authorized, verify the branch and remote first. Push only the owned
  topic with an explicit refspec such as `git push -u origin HEAD:refs/heads/<topic>`.
  Check for an existing PR before `gh pr create --base main --head <topic>`.
  Use a short title describing the change and a body covering user impact,
  relevant issue links, tests, results and open risks. Keep private evidence
  out of public text. Update the same PR for follow-ups.
- Drafts normally run preliminary checks. Mark ready to run selected checks,
  or request `full-build` when appropriate. Monitor `gh pr checks <number>`,
  address failures on the topic branch, and confirm **CI passed** on the
  latest revision before reporting green. Report the PR link and remaining
  issues. Leave merging to the authorized PR agent.
