# Sheep Launcher desktop checks

Use Prism only as a source reference. Never build, package, enroll, launch or
test it for QA. Keep existing account data outside the runtime untouched.

These signed-in desktop checks run locally. The macOS CI build runs the
[shared C++ backend tests](../README.md#github-actions) separately. A backend
pass does not update the desktop checklist.

## Outline the selected feature first

Read [the checklist](FEATURES.md) and inspect the mapped code at the pinned
revision. For example, for per-instance account selection, start with

```sh
python3 -B qa/checklist.py
python3 -B qa/run.py --list
python3 -B qa/run.py --outline --scenario accounts.instance_profile
git show 2dc9d80eb8054303bc6b96161897448997ab1511:launcher/LaunchController.cpp
```

The outline command reads the checklist without starting Tart. Confirm the
behavior in source before implementation or testing. Describe the starting
state, user actions, visible results, persisted state, cancellation and
failure paths. Flag extensions and intended differences separately. For
example, Prism falls back to the default for a missing profile while Sheep
blocks launch until a valid choice is made. A passing recovery check on
Sheep does not establish parity for that difference.

## Prepare once

Run from the repository root on macOS with Tart, uv and the Sheep build
dependencies installed. Before running `qa/prepare.sh`, set
`LAUNCHER_MSA_CLIENT_ID` to your registered public application ID or
configure it in the development build at `build/sheep`. Preparation builds
Sheep immediately using Cargo offline. Populate its cache once and skip
the clone if the stopped base exists.

```sh
cargo fetch --locked --manifest-path launcher/minecraft-workspace/Cargo.toml
tart clone ghcr.io/cirruslabs/macos-tahoe-base:latest sheep-qa-base
qa/prepare.sh
```

Rebuild changes with `qa/build-sheep.sh`.
Run live Tart commands outside the sandbox. A sandboxed Tart process may
report a running guest as stopped. Each persistent QA VM has its own lock
and a read-only payload share. Its installer replaces the QA runtime while
preserving saved accounts. Keep both VMs private, stopped between runs and
free of personal saves. Only the user signs in via each visible guest.

```sh
build/qa/venv/bin/python -B qa/run.py --enroll sheep
build/qa/venv/bin/python -B qa/run.py --authorize-ax
build/qa/venv/bin/python -B qa/run.py --accounts
```

Skip enrollment for a saved session. Stop on unavailable sign-in or rate limits.
Never fall back to demo mode. Check the active default before and after cases.
Keep preferences read-only unless the user authorizes a specific change.

### Choosing a signed-in VM

Ordinary signed-in checks use the first available enrolled slot, preferring
`sheep-qa-accounts` then `sheep-qa-secondary`. Each runner holds the slot
lock through guest shutdown. When all eligible slots are busy the runner
prints a waiting message and retries. Use `--vm NAME` to wait for one slot
without falling back. A session or authorization failure stops that run.
The saved-session check still runs on every signed-in test.

To reuse an existing secondary slot with a different name, put its exact
name on one line in the ignored file `qa/.secondary-vm` in each checkout.
Use that name in place of `sheep-qa-secondary` below. The name must start
with `sheep-qa-` and differ from the base and primary. The lock follows
the slot name across worktrees. Run `qa/run.py --help` with Python to see
the configured choices.

Enrollment, Accessibility authorization, account scenarios other than the
saved-session check, and `instance_management.shortcut_secondary` default to
the primary slot. Account reordering and default changes require the original
two-account VM and reject an explicit secondary selection. To check an existing
secondary session explicitly, run the following command.

```sh
build/qa/venv/bin/python -B qa/run.py --vm sheep-qa-secondary --accounts
```

Only explicit setup with `--enroll sheep` or `--authorize-ax` can create a
missing private slot from the stopped clean base. Use the same `--vm` on
both commands for secondary setup. Never clone an enrolled disk or copy
account files. New slots start with a private `.sheep-qa-setup` file.
Successful enrollment promotes it to `.sheep-account-qa`. The legacy primary
retains that designation. The secondary also needs the empty, private
`.sheep-qa-enrolled` marker. A successful explicit `--vm` run with
`--accounts` or `--record` can confirm an existing session and create the
markers under lock. Accessibility authorization alone cannot enroll a VM.

For isolated pool regression tests run `build/qa/venv/bin/python -B qa/test_vm_pool.py`.
These use temporary directories and mocked Tart commands only.

## Run only the changed feature

Select explicit IDs with repeated `--scenario` or a matching feature group.
The shortcuts group selects seven cases. accounts.instance_profile selects
four. Run all existing and new cases for the changed behavior on the current
Sheep build, plus directly affected workflows only. No full suite. For example,

```sh
build/qa/venv/bin/python -B qa/run.py --record --scenario instance_management.rename
```

Reset changed rows to Not run before testing. Only selected results and the
signed-in preflight are recorded. The tester sends the reviewer each expected
result, actual Sheep observation, differences and gaps. Follow AGENTS.md for
review and reruns. Withhold verification on missing checks, blocks or failures.
Never export profile details, credentials, logs or screenshots. Use in-memory
frames. Only on explicit request use a disposable signed-out diagnostic with
`qa/build-sheep.sh --offline` and `--offline` (rename) or `--account-ui`.
Only a reviewer-requested offline reproduction may use `--review-screenshots`.
Remove its files after review.

### Local FTB App imports

Run `build/qa/venv/bin/python -B qa/run.py --record --scenario modpacks.ftb_app_import`
on the rebuilt Sheep app. The scenario uses synthetic installations in the guest
and requires both FTB App settings locations to be unused. It checks discovery,
the remembered folder, filtering, sorting, cancellation, copy failures and two
imports across restart. It compares the copied game files and source trees,
then removes the fixtures and restores the guest preferences. The native folder
picker uses keyboard navigation. Sort order uses in-memory text recognition.
The online FTB catalog and FTB Legacy are outside this scenario.

### Offline profiles and skins

The `accounts` group checks offline name validation, local skin files, invalid
download inputs and confirmation cancellation. Select the following cases
explicitly to exercise additional workflows.

- `accounts.offline_profile` creates a temporary profile, restarts Sheep,
  checks duplicate rejection and removes the fixture. Get permission before
  each run or include reruns in the original request.
- `accounts.skin_import_url` and `accounts.skin_import_player` use the public
  MHF_Steve texture. They verify the downloaded bytes after restart and
  refuse to overwrite existing files.
- `accounts.skin_apply` and `accounts.skin_reset` run together. They temporarily
  change the public Minecraft appearance of the default profile. With explicit
  permission for apply, reset and restoration, set `SHEEP_QA_LIVE_SKIN=1`
  for the run and select either ID. Stop if the original appearance cannot be
  verified. Keep recovery material inside the guest.

### Guest accessibility controls

Run `build/qa/venv/bin/python -B qa/run.py --authorize-ax` once before testing
signed-in scenarios and again if the helper signature changes. Enable **SheepAX** under
Privacy & Security → Accessibility in the visible guest. This command starts
no launcher or test. The guest closes when the helper confirms trust or the
authorization wait expires. Do not grant host access or change the TCC database.
The signed-in package includes a locally compiled, ad-hoc signed LSUIElement
app. The runner starts it through LaunchServices in the guest. A normal query
checks trust without prompting. No network listener is installed.

Use stable IDs in Sheep. Query the focused window of the exact launcher, scope
actions to a dialog, and wait for the resulting state. For example, after
opening Create Shortcut on the tagged instance, use the following Python.

```python
dialog = ui.ax("sheep").within("shortcut-dialog")
dialog.get_by_id("shortcut-quick-play-server").click()
dialog.get_by_id("shortcut-quick-play-server").expect_checked()
dialog.get_by_id("shortcut-server-address").fill("example.invalid")
dialog.get_by_id("shortcut-submit").click()
dialog.get_by_id("shortcut-created").wait_until_visible()
```

The helper re-resolves controls while waiting and refuses ambiguous matches.
It never retries a dispatched press. Use `get_by_role("AXButton", name="OK")`
or `get_by_name(...)` with known synthetic or static labels only. Use
`inspect()` for role and action support, `tree()` for depth, role, presence
of an ID and allowlisted actions. Neither returns labels, IDs or field values.
Use `expect_selected()`, `expect_checked()`, `wait_until_actionable()` and
`focus()` where the platform exposes the corresponding state or action.

### ZIP and HTTPS imports

Run the combined Import page and the standalone commands together when
changing shared archive handling.

```sh
build/qa/venv/bin/python -B qa/run.py --record \
    --scenario modpacks.import_page --scenario modpacks.local_instance_zip_import \
    --scenario modpacks.local_mrpack_import --scenario modpacks.local_curseforge_import \
    --scenario modpacks.modrinth_trust_prompt --scenario modpacks.remote_import \
    --scenario modpacks.local_technic_import
```

The page check cancels extraction after browsing for an archive and after
entering its path in both the command palette and the Create Instance window. It verifies that staging is clean, inputs are
unchanged and abandoned imports leave no instance behind. A guest loopback
connection exercises download cancellation. The retry checks use disposable
local packs and a public Modrinth download, then verify files after restart. The native file chooser uses keyboard navigation. The source
field accepts accessibility input and hides its value from readback.

### Public archive compatibility

Run `build/qa/venv/bin/python -B qa/run.py --record --scenario modpacks.real_archive_import`
to exercise real local files through Create Instance. This opt-in check reads
only the named files below from the ignored `build/qa/archive-samples/` directory.
Review public inputs for personal files, links and unexpected content first.
The runner shares copies read-only. It never launches the imported games.

| Local filename | Public sample |
| --- | --- |
| `curseforge.zip` | [CABIN 2.1.9](https://github.com/ThePansmith/CABIN/releases/tag/2.1.9) offline CurseForge archive |
| `modrinth.mrpack` | [Simply Optimized 1.21.1-6.0](https://cdn.modrinth.com/data/BYfVnHa7/versions/12lXTVh0/Simply%20Optimized-1.21.1-6.0.mrpack) |
| `modrinth.zip` | Byte-identical copy of that client pack for the ZIP extension check |
| `modrinth-server.zip` | [Re-Console server files](https://cdn.modrinth.com/data/g9O0WaGR/versions/cTx3sf9T/re-console-serverfiles.zip) without client metadata, expected rejection |
| `prism.zip` | [Beyond Adventures 1.7.1](https://github.com/MinecraftLabs/beyond-adventures-modpack/releases/tag/v1.7.1) Prism distribution |
| `multimc.zip` | [Fabulously Optimized 6.3.0](https://github.com/Fabulously-Optimized/fabulously-optimized/releases/tag/v6.3.0) auto-update instance |
| `polymc.zip` | [Steve & Soundless’ Tech Modpack 0.3.0](https://github.com/Steveplays28/steve-soundless-tech-modpack-minecraft/releases/tag/0.3.0) shared MultiMC/PolyMC distribution |
| `technic.zip` | [Sodium 1.21 + Minimap](https://www.technicpack.net/modpack/sodium-121-minimap.1992249) with native Technic version metadata |

Read each outcome separately. The three launcher distributions use Packwiz.
Check the host and the HTTP warning for the PolyMC sample. Inspect the
approved command and bootstrap bytes in the disposable copy after restart.
Also check cancellation and import without setup. Keep this inspection
scenario free of game and installer launches. Missing samples block verification.

### Live archive checks

When the shared import task changes, include `modpacks.export_instance_zip`
and the four provider round trips in the same run as the import scenarios.
Use `modpacks.modrinth_archive_roundtrip`, `modpacks.atlauncher_archive_roundtrip`,
`modpacks.ftb_archive_roundtrip` and `modpacks.technic_archive_roundtrip`.

The provider round trips install public packs in tagged disposable instances.
They compare game files after export, reimport and restart without launching
Minecraft. If Sheep fails to quit, the runner can leave the tagged files in
the guest. Report the failed shutdown and incomplete cleanup. Confirm Sheep
has stopped and verify ownership of the fixtures before removing anything.

### Launching imported clients

Only select these scenarios when the user requests real client launches.
They execute third-party code with the guest's signed-in session. Review
the archives and pack sources first. Local launch cases check the archive
SHA-256 before import. Keep these cases out of ordinary inspection runs.
Use the trusted software GLFW build described below for Tart.

```sh
SHEEP_QA_SOFTWARE_GL=1 build/qa/venv/bin/python -B qa/run.py --record \
    --scenario modpacks.launch_import_modrinthpack
```

List the other cases with `python3 -B qa/run.py --list | grep modpacks.launch_`.
Each case imports a new disposable instance, checks it after restart and
starts it through Sheep. The provider cases launch only the reimported copy.
Prism and MultiMC use the approved HTTPS Packwiz commands. The separate
Prism skip case and the HTTP-only PolyMC sample launch bundled files alone.
The offline CurseForge case leaves unresolved dependencies alone. A title
screen in those cases does not verify the publisher’s complete mod list.
The server ZIP has no client to launch. Keep all cases out of worlds and
multiplayer servers. Stop on unavailable sign-in or rate limits.

The game checks disable first-run accessibility onboarding in the disposable
copy after comparing its original files. They use the guest Java 17 runtime
for compatible versions and Sheep's Java selection for the others. The
original MultiMC check must accept the Packwiz update and reach the menu
in one launch. After quitting Sheep, check that both the saved profile and
the fresh game log show Fabric 0.19.3. The separate
`modpacks.launch_import_multimc_current_fabric` check applies Fabric 0.19.3
to a fresh copy to match the reviewed live index. This result cannot establish
that the archived loader or automatic update worked.

Check the fresh Java process, signed-in player, title controls and Sheep's
Running state together. Recognize the title and Quit Game in memory. When
a custom menu shows Singleplayer, Multiplayer and Options or Mods together
without a recognizable Quit Game control, use Sheep's Stop Game confirmation
on the selected test instance. If a verified title ignores visual Quit Game,
request normal macOS Quit only for the unique Java process owning both
the fixture log and game directory. Report this fallback separately.
Verify the shutdown log, released process and
library return. Report partial launches and the exit method separately.

### Sheep-only account chooser

The following three scenarios require authorization to temporarily clear and
restore the default via Sheep's own UI. They are excluded from general runs.

```sh
SHEEP_QA_SOFTWARE_GL=1 build/qa/venv/bin/python -B qa/run.py --record \
    --scenario accounts.clear_default --scenario accounts.choose_once
SHEEP_QA_SOFTWARE_GL=1 build/qa/venv/bin/python -B qa/run.py --record \
    --scenario accounts.pick_at_launch
```

Use separate VM boots for the two game launches to isolate shutdown checks.
All tests check the recovery path before clearing the default. A salted
comparison digest in the disposable guest fixture identifies the original
profile even if row order changes. The first test checks cancellation and
the instance pin bypass. The other two check one-time and remembered launches
with actual game players. All verify recovery in a finally block and leave
demo mode untouched. No profile names or identifiers leave the guest.

### Instance shortcuts

| Case under `instance_management` | Required observations |
| --- | --- |
| `shortcut` | Desktop app, icon, executable and registration. Sheep must reject stale IDs on cold and warm startup and reach JVM validation after a rename. |
| `shortcut_target` | The generated shortcut contains the synthetic server address. The runner never connects to it. |
| `shortcut_options` | The explicitly selected primary profile matches the generated shortcut. |
| `shortcut_delete` | Cancel preserves the instance and shortcut. Confirm removes both after restart while the Seed and an unrelated Desktop file survive. |
| `shortcut_launch` | The saved command starts the real client, shows the title screen with the expected player, and exits through Quit Game. |
| `shortcut_world` | Create and save New World through Minecraft. A separate world shortcut must enter the save directly, hold its session lock and release it after Save and Quit. |
| `shortcut_secondary` | Sheep must pin and run the other enrolled profile while keeping the original default. |

The three live client scenarios use a clean, tagged Minecraft 1.20.1 instance
and a Java 17 runtime assembled by the host's Homebrew JDK. The VM needs
network access for vanilla metadata, dependencies and account refresh. Allow
up to ten minutes per client for first startup. The world case launches twice.
The runner compares the player from a fresh game log inside the guest. It
never returns player names, identifiers or log contents. The runner invokes
the saved Run.command with QA runtime paths. Finder activation is unverified.
Only remove tagged fixtures and matching bundles.

The stock Minecraft client can stop at GLFW error 65545 when Tart offers
only software OpenGL. Report this result separately. For a software-rendered
run, set `SHEEP_QA_SOFTWARE_GL=1` on the same signed-in runner command.
This requires the trusted local `build/qa/glfw-soft/src/libglfw.3.5.dylib`
build with the accelerated pixel format requirement removed. The fixture
sets Sheep's native GLFW override only on the disposable game instance.
The launcher builds, account preferences and global library settings are unchanged.

Use the official
GLFW 3.5.1 source archive from GitHub's refs/tags/3.5.1.tar.gz, verified against
Homebrew SHA-256 `5234f4f29473e9a06bc7847d8371858dd135d38466eeeaa652fdc9f8f9ff0c20`.
In the extracted QA copy under `build/qa/glfw-3.5.1`, remove only
`ADD_ATTRIB(NSOpenGLPFAAccelerated);` from `src/nsgl_context.m`. Then build locally.

```sh
cmake -S build/qa/glfw-3.5.1 -B build/qa/glfw-soft -G Ninja \
  -DBUILD_SHARED_LIBS=ON -DGLFW_BUILD_EXAMPLES=OFF -DGLFW_BUILD_TESTS=OFF \
  -DGLFW_BUILD_DOCS=OFF -DCMAKE_BUILD_TYPE=Release
cmake --build build/qa/glfw-soft
```

The copy scenarios create a tagged synthetic instance with a small world,
mod and config, packs, screenshots, preferences, server data and playtime.
The tester checks the new instance's configuration and file identities after
shutdown and writes only to a disposable copied save once it proves the
source has a separate file. The fixture removes its own tagged data after
each case. Sheep protects saves by default. Clone checks verify independent
data after copying and cannot measure physical disk block sharing.

### Profiler launch

Select `launching.profiler`, `launching.profiler_cancel` and
`launching.profiler_failure` on the updated host build. These signed-in
cases use a disposable Minecraft 1.20.1 instance and guest-local profiler
stand-ins. They check the exact command arguments against the live bootstrap
JVM, the pause before Minecraft starts, cleanup after cancelling or receiving a
helper error, and the saved instance selection across restarts. The VisualVM
case continues to the real Minecraft title screen and checks that the optional
disable setting persisted. The cases verify the launch protocol and user
confirmation. Actual attachment and profiler data collection need the vendor
applications. The same software-rendered GLFW option applies to the title
screen.

#### Vendor verification on macOS (2026-12-15)

- **VisualVM 2.2.2 passed in Tart.** The profiler connected to the suspended
  JVM and stayed connected as that JVM loaded a disposable world. Live thread
  counts, CPU samples and heap data changed during play. Save and Quit released
  the world lock, and exiting Minecraft closed the connection.
- **JProfiler remains untested on native macOS.** In the Apple silicon Tart
  guest, attaching JProfiler 16.3.1 crashed the Java 17 game process with
  `SIGILL` in `libjprofilerti.jnilib`. The same crash occurred on an isolated
  Java 17 process with JProfiler 16.3.1 and 16.1. Live sampling and cancellation
  with an attached JProfiler client remain unverified. The passing automated
  cancellation case uses a stand-in.

## Theme color checks

Run `python3 -B qa/theme_audit.py` to check for unreferenced registered colors and literal colors in workspace controls. The check excludes the theme definitions, native window artwork, picker swatches and fixed illustrations. It checks source references and cannot establish runtime visibility.

For local render comparisons, run `python3 -B qa/theme_audit.py --compare BEFORE AFTER` with Pillow installed. Both folders should contain a folder for each built-in theme named after its lowercase display name with spaces replaced by hyphens. Each contains `library.png`, `appearance.png`, `tabs.png`, `palette.png` and `dialog.png` captured with identical synthetic data and geometry. The check compares every RGBA channel. Keep local captures outside Git.

Check compact theme overrides against the final component backgrounds. A
four-color theme inherits the rest of its palette at runtime. Saving it
should keep explicit choices separate from inherited colors. A component
override in v2 affects only that component. Check the foreground after
changing the fill, including hover and pressed states. An explicit foreground
should survive those changes.

For visual comparisons, the Rex presets use sampled workspace and Settings
surfaces alongside the design tokens. Petal Paper, Iris Mist and Plum Dusk
retain their Sheep palettes. Compare Catppuccin against the
[upstream palette](https://catppuccin.com/palette/). Its selection blends
Overlay 2 at 25% over Base. Latte uses white on Blue for contrast. The
wallpaper illustrations stay fixed while the miniature windows reflect the
selected light and dark palettes.
