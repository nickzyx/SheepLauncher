# Sheep Launcher verification

## Product scope

Sheep supports offline import and export of local CurseForge ZIPs only.
Do not add online CurseForge integration or put provider features in the
Prism parity backlog. Mark those features as unavailable in QA inventories.

Support local FTB App imports and the current FTB catalog. Omit FTB Legacy,
including its catalog, pack installation and private pack codes. Keep those
workflows marked unavailable in QA inventories and out of the parity backlog.

## Branch ownership and immediate testing

`main` stays the default branch and the target for new PRs. Feature and GUI
agents work in separate worktrees, push only their own topic branches and
follow the [pull-request skill](.agents/skills/pull-request/SKILL.md).
Leave existing PRs intact. For a preview, share each trusted local branch,
commit ID, dependencies and known gaps with the PR agent as soon as it is
ready. There is no need to wait for a push, PR, CI or merge.

Only the PR agent manages the local `integration` worktree and runs the
[integration-build skill](.agents/skills/integration-build/SKILL.md).
Never push integration, configure an upstream for it, base PRs on it,
merge it into main or publish a combined snapshot. Keep each topic's
review and verification separate. A preview does not establish a QA pass.

## Keep topic worktrees current

Before starting a task, before submitting or updating a PR, and on each
confirmed merge notice, follow [Sync with main](.agents/skills/pull-request/SKILL.md#sync-with-main).
Fetch and compare `origin/main` in your own worktree. Preserve unfinished
work and report deferred updates. Start the next task after a merged PR
on a fresh owned branch from the latest `origin/main`. Bring an active
topic up to date at a clean checkpoint and rerun affected verification.
Never reset, automatically stash, rewrite shared history or force-push to sync.

After each authorized, verified merge into `main`, the PR agent confirms
the merged commit is on the remote branch, then notifies both the feature
and GUI agents and checks their acknowledgements. Include PR numbers and
the new main SHA. Report outstanding syncs. Build approval alone does not
trigger a merge or a merge notice.

## Implementation agents

Spawn implementation agents with `model="gpt-6.2-sol"`,
`reasoning_effort="medium"` and `fork_turns="none"`. If an existing
implementation agent uses another configuration, start a fresh agent.

## Test agent

Spawn the VM end-to-end tester with `model="gpt-6.3-astra"`,
`reasoning_effort="low"` and `fork_turns="none"`. Include the test scope,
checkout, reviewer ID and verification instructions in its assignment.
If an existing tester uses another configuration, start a fresh tester.
This preference applies only to the tester.

## Reviewer requirements

Spawn the reviewer with `model="gpt-6.3-astra"`, `reasoning_effort="medium"`
and `fork_turns="none"`. If an existing reviewer uses another configuration,
start a fresh reviewer.

The orchestrator must include these requirements in every tester and reviewer
assignment. Use the instructions and QA resources in the checkout under
test. For a separate worktree, provide any local setup details privately
and verify that the build under test includes the worker's changes.

Whenever an agent modifies a feature, rerun **all existing end-to-end scenarios
for that feature alongside the new verification** on the updated build. Report
affected workflows in other areas when changing shared code. The reviewer must
compare the changed behavior with the scenario library and confirm directly
with the tester which existing and new checks ran and their outcomes. Previous
passes do not count. Report any missing coverage, failures or blocks and withhold
verification until resolved. Repeat affected checks after follow-up edits.

## Public history and staged review

Before pushing, run `python3 -B .github/scripts/quality.py lint --base origin/main`
from a clean checkout. For an existing stacked PR, use its actual base.
See [local linting](README.md#local-linting) for setup.

Treat everything pushed as permanently public. Before every commit, the
committing agent must review the staged file list and contents and run
this scan on the final index. The reviewer must confirm it was done. Suppress
matched lines so private values cannot enter transcripts.

~~~sh
git diff --cached | rg -n '/(Users|private/var)/|\.ts\.net|ses_[A-Za-z0-9]{20}' > /dev/null
~~~

Exit 0 means matches. Exit 1 means no matches if Git succeeded.
Stop on a match or tool error. Inspect privately, remove sensitive material
from the proposed commit, then repeat the review after any staging changes.

The pattern covers only some identifiers. Manually check filenames, staged
changes, binary assets and the proposed commit message for the following
material and exclude it from every commit.

- Secrets, tokens and credential file contents
- Personal home directories, temporary paths, hostnames and machine names
- Agent handoff notes such as REVIEW-TO-PARENT.md, raw evidence, screenshots
  from tests, logs and test artifacts

Report only a sanitized verdict. If an earlier local commit contains private
material, stop before pushing and flag it. Deleting it in a later commit
leaves the original in history.

## Signed-in VM workflow

Build on the host. Run end-to-end tests inside the local Tart VM following
[qa/README.md](qa/README.md). Every normal run uses the user's separately
enrolled Microsoft account in Sheep with synthetic fixtures. Never build,
stage, launch, enroll or test Prism for QA. Preserve its upstream test files.
Before implementing or testing a feature, read the pinned Prism source and
outline its inputs, actions, observable results, persistence, cancellation
and errors. Identify deliberate Sheep differences and missing coverage.
Test only that feature on Sheep builds, including directly affected cases.
Never run the whole suite. Compare observations to the source outline.

Use [the feature checklist](qa/FEATURES.md) to identify the corresponding
Prism behavior. Keep its source mappings current and reset changed behaviors
to `Not run` until retested. Run `python3 -B qa/checklist.py` to validate it.
The tester uses `--record` on signed-in runs to update only the selected
scenarios and account preflight. Report any untested behavior explicitly.

Use trusted local builds only. Keep personal saves out of the VM. Only the
user completes Microsoft sign-in. Keep account tests read-only unless the
user requests a specific change. If the Sheep session is unavailable, report
the block. Never switch to demo mode to get a passing result. Only use
offline diagnostics when the user specifically wants a signed-out case.

Assign the tester and reviewer each other's agent IDs. The tester messages
the reviewer directly with the scenario, expected behavior from source, observed Sheep behavior,
failures and gaps. The reviewer sends the verdict and actionable findings
to the orchestrator. Do not create handoff files.

Account-order checks require explicit permission to temporarily reorder
the two saved accounts, including reruns. Restore the original order in
cleanup and verify that the default never changes. Stop if recovery cannot
be confirmed. Reordering permission does not cover changing the default.

Never export account files, credentials, device codes or identifying profile
details. Process frames in memory. Only use --review-screenshots for an
explicit reviewer request on a synthetic offline reproduction. Remove
those files when the review ends.

## Accessibility and feature scope

For each new or changed Sheep control, expose a stable, unique GPUI
`accessibility_id` in addition to the internal element ID, with the correct
role, accessible label, current state and actions. Keep IDs independent of
localized text, account identifiers, secrets and personal paths. Share user
actions with the normal UI. Never expose secret field contents. Cover loading,
disabled, success and failure states where relevant. Verify these through
the guest AX driver in the feature's end-to-end scenarios. See qa/README.md.
Report unsupported actions and any visual fallback explicitly. Never weaken
persistent outcome checks to accept a successful accessibility action alone.

Run only the requested feature's scenarios plus mandatory saved-session
preflight. After a feature edit rerun its existing and new cases together.
Flag potential cross-feature impact for the user before expanding test scope.
