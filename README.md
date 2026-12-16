# SheepLauncher

SheepLauncher is a Minecraft Java Edition launcher for macOS. You can run two instances side by side in one window, move between them with keyboard shortcuts, and keep other instances open in tabs. Each game runs in its own JVM.

Choose **Accounts → Manage Accounts → Add Account** to sign in with Microsoft. Scan the QR code or open the link and enter the displayed code. Use the Accounts menu to switch profiles or choose Minecraft Demo. Skin and cape previews are local and leave your online appearance unchanged.

SheepLauncher is an independent fork of [Prism Launcher](https://prismlauncher.org/). The Prism Launcher project is unaffiliated with SheepLauncher and does not endorse it.

## Using the workspace

Right-click an empty area of the instance pane and choose **New Instance** to create a vanilla instance or **New Group** to organize instances. To play side by side, launch one instance, press `⌘D` to split the pane, then launch a different instance in the new pane.

| Action | Default shortcut |
| --- | --- |
| Open the command palette | `⌘⇧P` |
| Open a new tab | `⌘T` |
| Split right or down | `⌘D` or `⌘⇧D` |
| Focus an adjacent pane | `⌥⌘` + arrow key |
| Zoom or restore a pane | `⌘⇧Return` |
| Open settings | `⌘,` |

You can group and copy instances, set memory limits, edit notes, open saved worlds, and watch the live console. Use the instance editor to manage installed mods and screenshots. Browse Modrinth, ATLauncher, FTB and Technic packs from Create Instance.

## Opening Sheep from the command line

Opening Sheep again brings the existing window forward. Each data directory has its own launcher, and you can still play multiple games in one window. Use `--dir PATH` to select a different Sheep data directory.

Run the executable inside the app bundle, for example `/Applications/SheepLauncher.app/Contents/MacOS/SheepLauncher`, with any of these arguments.

- `--launch MyInstance` launches by instance folder ID. Add `--profile Alex` for an exact saved profile name or `--offline Guest_1` for a temporary name. Add `--world MyWorld` or `--server localhost`. The server takes priority if both are given.
- `--import "My Pack.zip"` opens the import dialog. You can also pass files or direct HTTPS archive links as positional arguments. Sheep offers imports one at a time for review. A Modrinth modpack link opens a catalog search.

Use separate commands for launching and importing. Sheep forwards requests to the running launcher. A successful handoff means Sheep received the request. Check the launcher for the result.

## Launching offline and managing accounts

For one session, select an instance and choose **Launch Offline**. Enter a player name with 3–16 letters (A–Z or a–z), digits or underscores. Sheep uses the selected profile’s UUID and discards the temporary name when the session ends. You need a saved account that owns Minecraft Java Edition and the game files already installed. To play again, quit the game and choose **Launch Offline** again.

If Sheep can’t find an eligible account at launch, choose **Sign In**. If the saved session has expired, choose **Reauthenticate** and sign in with the same Microsoft account. Launch the instance again after sign-in. Cancelling the prompt leaves the game closed.

Once you sign in with a Microsoft account that owns Minecraft Java Edition, choose **Accounts → Manage Accounts → Add Offline Profile**. Enter a 3–16 character name using A–Z, a–z, 0–9 or underscores and press Return. Creating a profile keeps your current default. Select the new profile from Accounts to use it for offline play.

To manage skins, select a Microsoft profile in **Manage Accounts** and open **Skins**. Use **Import Skin** for a 64×64 or 64×32 PNG, **URL** for a direct HTTPS image link, or **Player** for a Minecraft username. Select a saved skin to rename it or permanently delete its local file. Sheep protects skins in use by saved profiles.

Choose Classic or Slim and preview the result before choosing **Apply**. **Reset skin** restores the default Minecraft skin. Both actions ask for confirmation before changing the online profile and keep your cape.

## Import and export instances

To copy a pack you already play in the **FTB App**, close the game and choose **New Instance → FTB App**. Sheep looks for installed packs in the folder configured by the FTB App. If a pack is missing, browse to the folder containing the individual instance folders. Sheep remembers that location.

Search by pack name or sort by Minecraft version or name. Select a pack, edit its name or group if desired, then choose **Import Instance**. Sheep creates an independent copy in its primary instances folder, including saves, mods, playtime and available artwork. It records the Minecraft and supported loader versions for launch. Changes to the copy stay in Sheep.

Only import installations you trust. Mods and Java arguments can affect what runs at launch. Sheep warns when it skips unsupported Java arguments or cannot identify the specified loader. Check the instance settings before launching if you see a warning. Imports containing file links or special files are rejected. FTB Legacy packs and private codes are unsupported.

Choose **New Instance → Import** to browse for a Prism, MultiMC, PolyMC, Technic or CurseForge ZIP, or a Modrinth client pack (`.mrpack` or `.zip`). You can also paste an absolute file path, a local `file://` URL or a direct HTTPS download link. Sheep suggests a name from the filename. Edit the name or choose a group, then select **Import Instance**. Only import files from sources you trust. Mods can run code when you launch the game.

HTTPS downloads must be direct links up to 2 GiB without redirects. You can cancel during download and while Sheep extracts the archive. If an import fails, correct the path or link and retry.

You can also drop a supported archive or a direct HTTPS link onto the instance library. Sheep opens multiple dropped items in order. Confirm or close each import to move to the next item. Drop a Modrinth project link such as `modrinth://modpack/fabulously-optimized` onto the library to review the project and choose a version. If macOS uses Sheep for `modrinth://` links, opening one in a browser brings up the same project.

CurseForge imports require a local ZIP. For v1 archives, Sheep installs the Minecraft and loader profile and bundled overrides. Sheep does not fetch CurseForge files. If the manifest lists dependencies, open **Instance Folder** and review `curseforge-files.json`. Install required files manually before playing. The list records the original project IDs, file IDs and required flags. It does not track subsequent changes.

Instance ZIPs transfer standard Minecraft and loader versions and the selected game files. Imported instances have a new identity and are independent of the original provider’s update service. Sheep skips server lists, screenshots, custom icons and folders outside the supported categories. Instances with custom launcher components are unsupported. Keep the original if you need a complete backup.

Some local instance ZIPs include a Packwiz installer. Sheep shows the pack host and asks before enabling the installer. Approval lets the bundled JAR run before each game launch and download files. Only approve archives and hosts you trust. Plain HTTP lets others alter those downloads in transit. You can skip setup to keep the included files, but the pack may be incomplete. Sheep discards other imported launch commands.

To share an instance, stop the game, select the instance and choose **Export Instance…**. Choose Instance ZIP, Modrinth (`.mrpack`) or CurseForge ZIP. Select categories, then optionally choose individual files within them. File preview supports up to 5,000 files. Save to a new file outside the instance folder.

Modrinth and CurseForge exports bundle selected files directly as overrides, including mod JARs. Review private information and redistribution permissions before sharing. Sheep does not look up hosted versions. To reimport a Modrinth archive with bundled mods, open it from disk and confirm that you trust its source. For CurseForge you can include the original references from `curseforge-files.json`. In that case, deselect any corresponding local copies to avoid duplicates.

- Sheep includes mods, mod configuration and scripts, resource packs, shader packs, and modpack data by default. **Modpack data** includes recipes and other data packs in `datapacks`, menu assets in `fancymenu_data`, and files in `resources` and `asm`. **Mods** also includes `bin/modpack.jar` and `bin/version.json` when present.
- Select **Game options** to include `options.txt` or **World saves** to include your worlds. Both are off by default.

## Color themes and icon packs

Open **Settings → Appearance** and click a theme card to apply it. Sheep remembers separate light and dark choices. In **Auto**, macOS determines which choice is visible. The gallery includes 62 themes. All work offline without Rex installed. In addition to 41 palettes adapted from Rex and three Sheep originals, the gallery groups the following themes by family.

| Family | Light Mode | Dark Mode |
| --- | --- | --- |
| [Catppuccin](https://github.com/catppuccin/catppuccin/blob/main/docs/style-guide.md) | Latte | Frappé, Macchiato, Mocha |
| [Tokyo Night](https://github.com/tokyo-night/tokyo-night-vscode-theme) | Light | Night, Storm |
| [Rosé Pine](https://github.com/rose-pine/rose-pine-theme) | Dawn | Main, Moon |
| [Gruvbox](https://github.com/morhetz/gruvbox) | Light | Dark |
| [Solarized](https://github.com/altercation/solarized) | Light | Dark |
| [Nord](https://github.com/nordtheme/nord) | Snow Storm | Polar Night, Frost, Aurora |

The Nord variants are Sheep designs based on Nord’s four color groups. Catppuccin uses Blue as its default accent.

For the closest match to Rex, use **Classic** with **Tint with theme** enabled. Each pane header shares the pane’s background. The active tab uses the focused tab color, and instance tiles use the selected navigation color. You can still override individual colors in a copy of a theme.

### Create a theme

1. In **Settings → Appearance**, click **New** beside Light Mode or Dark Mode. To start with an existing preset, choose it and click **Edit Theme**.
2. Name the theme. In **Basic**, choose the background, surface, text and accent. Click a swatch or enter a hex color. Sheep derives the other colors and warns when common text and background pairs have low contrast.
3. Turn on **Live Preview** to try the colors across the launcher. **Cancel** discards the draft and restores the previous appearance. Save to keep it. Editing a built-in preset creates a copy.

**Advanced** changes shared colors such as hover fills, borders, status messages and console colors. **Component Overrides** changes a single element, such as the active tab. **Reset** removes an override and shows the inherited value. Sheep applies the full palette automatically in both light and dark modes. The **Colors** checkbox in the console controls whether log output uses those colors.

### Share a theme

Use **More → Export Theme** and import the ZIP from Appearance. Put one theme folder in each ZIP.

- New color themes use `sheep-theme-v2`. The [Midnight example](launcher/minecraft-workspace/examples/themes/Midnight/theme.json) is a complete four-color theme. Existing `sheep-theme-v1` themes retain their original editor and format. Earlier Sheep files with `"launcher": {"version": 1}` also load.
- For an icon pack, put `sheep-icons.json` beside your artwork folders. For example, `{"name":"Meadow","directories":["scalable","instances"],"inherits":["workspace"]}` searches the listed folders in order for SVG or PNG files, then falls back to the built-in workspace icons. Use `scalable/settings.svg` for the settings icon and `instances/grass.png` for the grass instance icon.

Sheep skips Prism widget themes and `index.theme` icon definitions. Existing files stay on disk.

<details>
<summary>How Sheep maps Rex colors to launcher components</summary>

| Sheep component | Color source |
| --- | --- |
| Workspace and Settings window | Rex canvas |
| Library, group headers, pane headers and pane contents | Rex pane fill |
| Active tab and its outline | Focused Rex tab fill and border |
| Instance and Settings sidebars | Rex sidebar fill and outline |
| Instance tiles and selected navigation rows | Rex navigation selection |
| Search field, Settings cards and active switches | Corresponding Rex Settings controls |
| Command palette and dialogs | Raised surface, overlay controls and accent selection |
| Launch buttons and checkmarks | Accent fill and its paired foreground |
| Destructive buttons | Danger surface and danger text |
| Game logs | Terminal background, selection and log-level colors |

To add a built-in theme, give it a stable ID and fill in one [palette](launcher/minecraft-workspace/src/workspace/preferences/schemes/presets.rs). To style a new component, reuse a [registered color](launcher/minecraft-workspace/src/workspace/theme/registry.rs) or add a role and [map it once](launcher/minecraft-workspace/src/workspace/theme/rex.rs) for all themes. The catalog tests check each role and its value in a saved copy. Native window buttons, illustration artwork and game assets keep their own colors.

</details>

## Build and run on macOS

Install a current Rust toolchain with Cargo, Xcode with the Metal toolchain, and Homebrew. Run these commands from the repository root.

For Microsoft sign-in, set `LAUNCHER_MSA_CLIENT_ID` to your own public application ID before configuring CMake. Optionally set `SHEEP_MSA_APP_NAME` to the name users will see on the Microsoft sign-in page. No client secret is needed. CMake retains the registration in the local build directory across rebuilds. Set `LAUNCHER_MSA_CLIENT_ID` to an empty string during configuration to return to demo mode. Changing registrations requires signing in again.

```sh
git submodule update --init libraries/libnbtplusplus
brew install cmake ninja qtbase qtnetworkauth extra-cmake-modules cmark \
  qrencode tomlplusplus libarchive pkgconf openjdk@17

export JAVA_HOME="$(brew --prefix openjdk@17)/libexec/openjdk.jdk/Contents/Home"
cmake -S . -B build/sheep -G Ninja \
  -DSHEEP_BACKEND=ON -DBUILD_TESTING=OFF -DCMAKE_BUILD_TYPE=Release \
  -DCMAKE_PREFIX_PATH="$(brew --prefix libarchive)" -DCMAKE_POLICY_VERSION_MINIMUM=3.5
cmake --build build/sheep --target sheep-backend --parallel 6

cargo build --locked --manifest-path launcher/minecraft-workspace/Cargo.toml \
  --target-dir build/sheep/cargo
cp build/sheep/cargo/debug/minecraft-workspace build/sheep/SheepLauncher
./build/sheep/SheepLauncher
```

For subsequent launches, run `./build/sheep/SheepLauncher`. Keep `sheep-backend` and its `jars/` directory together. The client looks for the backend beside its own executable unless you set `SHEEP_BACKEND` to the backend’s absolute path.

JDK 17 builds the launcher’s Java helpers. Minecraft may need a different Java version depending on the instance.

## Parallel development and test builds

Keep `main` as the default branch. Feature and GUI agents each work on a
topic branch in their own worktree. Each pushes only that branch and opens
a separate [pull request](.agents/skills/pull-request/SKILL.md) against
`main`. Keep current PRs on their existing bases. As soon as a change is
ready to try, send the PR agent the local branch and commit ID, dependencies
and known issues. Testing can start before the first push.

After a verified, authorized merge into `main`, the PR agent sends both
developers the merged PR numbers and updated main commit. Each agent
[checks upstream](.agents/skills/pull-request/SKILL.md#sync-with-main)
on receipt, before starting work and before submitting or updating a PR.
Completed topics stay intact. The next task starts on a fresh branch from
`origin/main`. Active topics incorporate upstream changes at a clean
checkpoint and repeat affected checks. These are agent responsibilities.
There is no background pull or automatic merge on build approval.

The PR agent alone owns the local `integration` worktree. Never publish that
branch or merge the combined snapshot into main. To request a build, name
the topics to include. The PR agent follows the
[integration build guide](.agents/skills/integration-build/SKILL.md).
With the macOS prerequisites installed, a populated Cargo cache, the pinned
submodule initialized and the public application ID configured, a typical
run from the tooling checkout looks like this

```sh
tool="$PWD/tools/integration_build.py"
cd ../integration
python3 -B "$tool" --plan "$feature_sha" "$gui_sha"
python3 -B "$tool" "$feature_sha" "$gui_sha"
```

Use the actual local commit IDs. The script requires Git with
`merge-tree --write-tree --merge-base` support. It uses the local
`origin/main` snapshot by default. Refresh that ref when needed or pass
`--base` explicitly. No push, GitHub check or merge is required.
Each invocation recomputes the requested combination and reuses unchanged
source files and Ninja and Cargo outputs. The private index leaves the
integration checkout, staged work and topic branches untouched.

Open `build/integration/SheepLauncher.app` in the integration worktree
after a successful build. The adjacent `inputs.json` records exactly what
was built. If topics conflict, resolve the conflict separately and retry.
The previous preview remains available. A preview does not replace
[signed-in verification](qa/README.md), reviewer signoff or CI.

## Local linting

From a clean checkout, run the following before pushing. Use the PR's actual target branch in place of `origin/main` for stacked changes.

```sh
python3 -B .github/scripts/quality.py lint --base origin/main
```

The command checks the committed diff since the merge base for private identifiers, whitespace, conflict markers, workspace comments and formatting. It runs Clippy when the PR would select it and clang-tidy on changed Sheep C++ files and changed lines in shared C++ code. CI still checks the merged tree and the full Sheep backend.

On macOS, install the tools with `rustup component add rustfmt clippy` and `brew install llvm`. For C++ changes, prepare the compilation database and generated headers using the macOS build instructions above. Set `-DBUILD_TESTING=ON` and add `-DCMAKE_DISABLE_PRECOMPILE_HEADERS=ON` when configuring CMake, then run

```sh
cmake --build build/sheep --target Launcher_logic_autogen sheep-backend_autogen LauncherTests_autogen --parallel 4
```

If you use a separate build directory, set `SHEEP_BUILD_DIR` to that directory when running the lint command.

## GitHub Actions

**CI passed** summarizes the checks selected for each ready PR. For branch protection, replace the four previous required checks with this single check. If a selected job fails or unexpectedly skips, the summary identifies the job to inspect.

Open a draft for source checks only. Mark it ready to run the [checks selected from the entire PR diff](.github/scripts/build_risk.py), including deleted and renamed files. Add the `full-build` label to run the macOS build and both linters even on a draft. Removing it restores automatic selection. Unrelated labels leave running checks alone. New PR revisions cancel superseded runs.

| Change on a ready PR | Clippy | Clang-Tidy | macOS bundle |
| --- | --- | --- | --- |
| Documentation or Python tests under `qa/scenarios/` only | — | — | — |
| Rust UI or workspace assets | Linux | — | — |
| Rust native integration | macOS | — | Yes |
| C++ backend | — | macOS | Yes |
| Build configuration or unknown inputs | macOS | macOS | Yes |
| CI, Cargo or Clang-Tidy configuration | Both platforms | Both platforms | Yes |

Mixed changes combine the applicable checks. Every run checks the source diff for local identifiers, whitespace errors, conflict markers, workspace comments and formatting. Clippy checks the GPUI client with locked dependencies. Linux uses the `linux-lint` feature and verifies module inclusion. Clang-Tidy checks the Sheep backend and headers plus changed lines elsewhere in C++. Both linters treat warnings as errors.

The Linux source job also compiles Python scenarios and validates the QA checklist. Changes to the QA runner, build scripts and unknown files still trigger the full macOS checks. Shared C++ changes run up to three clang-tidy processes at a time.

Pushes to `main` select relevant macOS linters and verify the app bundle for application changes. For a single merge commit or squash, CI can reuse the macOS bundle, Clippy and clang-tidy independently. A squash must map to exactly one merged PR from this repository targeting `main`. Each reused job must have succeeded on the same macOS runner label in a successful PR run with the exact PR head, previous main commit and resulting Git tree. The CI summary identifies the reused runs. A missing match, failed lookup, direct push or multi-commit update runs the required checks again.

For stacked work, let the dependency land before marking a dependent draft ready for its full checks. If `main` advances after a PR run, the new combination needs fresh verification. Local integration testing can continue throughout.

CI caches Cargo downloads, compiled Rust dependencies and C/C++ compiler outputs. Rust dependency caches are separate by job, platform, architecture, compiler and SDK, Cargo inputs and workflow. The local launcher crate and native bridge rebuild on every selected Rust job. Manual dispatch runs all macOS checks. Every Saturday at 05:17 UTC, CI runs them without restoring caches.

Each fresh macOS bundle job runs the shared C++ backend tests before building the GPUI client. To run just those tests locally, configure the Sheep build with `-DBUILD_TESTING=ON`, then run

```sh
cmake --build build/sheep --target LauncherTests
ctest --test-dir build/sheep -L '^backend$' --no-tests=error --output-on-failure
```

**CodeQL** scans Actions, C/C++, Java, Python and Rust on Mondays at 06:23 UTC and on manual dispatch. Keep GitHub's CodeQL default setup disabled to avoid conflicting uploads.

Review sensitive material before pushing because Actions runs after commits reach GitHub. Rust and [signed-in VM tests](qa/README.md) stay local. The [feature checklist](qa/FEATURES.md) tracks desktop coverage. Release packaging, signing and publishing remain disabled in CI. Inherited workflows are archived in `.github/disabled-workflows`.

## How it works

- The [Rust GPUI client](launcher/minecraft-workspace) draws the workspace and manages tabs, panes, themes, and keybindings. A [native macOS agent](launcher/minecraft-workspace/src/game_window_agent.m) in each JVM positions the game window and coordinates keyboard focus.
- The [C++/Qt backend](launcher/sheep) runs Prism’s launcher logic in a separate process without a visible Qt interface. It manages the instance library, Java runtimes, downloads, and game processes.
- The two processes communicate over a private Unix socket using JSON-RPC 2.0. The backend sends progress, prompts, logs, and exit status to the client.

By default, SheepLauncher stores data under `~/Library/Application Support/Minecraft Workspace/Sheep/`. The `workspace/` directory holds GPUI preferences and `prism/` holds instances, saves, and downloads. This keeps SheepLauncher separate from an existing Prism Launcher installation. To use a different game library, set `SHEEP_DATA_DIR` to an absolute path dedicated to SheepLauncher.

## License and credits

The launcher code is licensed under [GPL-3.0-only](LICENSE). See [THIRD_PARTY_NOTICES](THIRD_PARTY_NOTICES) for upstream credits and third-party licenses, including work from Prism Launcher, PolyMC, and MultiMC. Prism Launcher’s logo and related assets are licensed under CC BY-SA 4.0.

SheepLauncher ships with empty Microsoft, CurseForge, and Imgur credentials. If you distribute a fork, use your own registrations or leave those integrations disabled. See [CMakeLists.txt](CMakeLists.txt) for the build settings.
