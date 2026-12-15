---
name: integration-build
description: PR agent only. Combine trusted unmerged local SheepLauncher commits into an incremental macOS test app, rebuild a reviewed staged integration snapshot, or diagnose local integration conflicts without publishing.
---

# Local integration builds

Only the PR agent runs this workflow. Keep `integration` local, without an
upstream. Never push it, use it as a PR base, merge it into main, or change a
developer's worktree. See [AGENTS.md](../../../AGENTS.md).

## Select the inputs

1. Use `git worktree list` to find the integration checkout. If absent and
   the branch is new, run `git worktree add --no-track -b integration ../integration origin/main`.
   For an existing unoccupied branch use `git worktree add ../integration integration`.
   Never reset an existing checkout. Check its HEAD, status and staged diff.
2. In the tooling checkout save `tool="$PWD/tools/integration_build.py"`,
   then change to the integration root. The tooling can come from a newer
   checkout. Review the agent-supplied local tips and their diffs against
   the base. Build only trusted code. Read [macOS setup](../../../README.md#build-and-run-on-macos).
   Initialize the pinned libnbtplusplus submodule and populate Cargo's locked
   cache once. Use the public application registration from the integration
   build cache or environment. Never copy account files.
3. Choose a locally available base (default `origin/main`) and explicit
   topic refs or SHAs. Use immutable SHAs for repeatability. No GitHub access
   is required. Example from the integration root, using shell variables
   holding the reviewed commit IDs

   ```sh
   python3 -B "$tool" --plan "$feature" "$gui"
   python3 -B "$tool" "$feature" "$gui"
   ```

   Each plain tip contributes changes from its common ancestor with the
   base. For stacked work list the parent first, then `"$parent..$child"`.
   Pass all desired inputs again each time. Omit a topic to isolate a bug.
   A normal run excludes existing staged and unstaged work.
4. To reuse manually reconciled changes, review the index and confirm which
   tips it includes. Run `git write-tree` and pass that exact ID as
   `--base HEAD --staged "$tree"`. Include only additional topics or
   `"$previous..$updated"` for a fast-forward update to an included tip.
   Recheck the base after a rebase. Never silently substitute a stale tree.
   If merging fails, report the conflicting paths. Reconcile separately
   in a PR-agent-owned checkout or request a topic fix. Do not drop a
   requested input, overwrite work, or imply an old build is current.

## Deliver the build

The [tool](../../../tools/integration_build.py) uses a private Git index,
generated source and incremental Cargo/Ninja outputs in `build/integration`.
Do not edit generated files. Compare the recorded base, input SHAs and tree
in `inputs.json` with the request. Report the absolute path to
`build/integration/SheepLauncher.app`, conflicts, exclusions and test status.
No sign-in, launch, push, PR change or merge is part of building. A signed
app is ready for manual testing. For verification follow the separate
signed-in VM and reviewer requirements in AGENTS.md on the updated sources.
