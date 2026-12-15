# SheepLauncher

SheepLauncher is a Minecraft Java Edition launcher for macOS. You can run two instances side by side in one window, move between them with keyboard shortcuts, and keep other instances open in tabs. Each game runs in its own JVM.

Choose **Accounts → Manage Accounts → Add Account** to sign in with Microsoft. Scan the QR code or open the link and enter the displayed code. Use the Accounts menu to switch profiles or choose Minecraft Demo. Skin and cape previews are local and leave your online appearance unchanged.

SheepLauncher is an independent fork of [Prism Launcher](https://prismlauncher.org/). The Prism Launcher project is unaffiliated with SheepLauncher and does not endorse it.

## Using the workspace

Choose **Add Instance** to create a vanilla instance. To play side by side, launch one instance, press `⌘D` to split the pane, then launch a different instance in the new pane.

| Action | Default shortcut |
| --- | --- |
| Open the command palette | `⌘⇧P` |
| Open a new tab | `⌘T` |
| Split right or down | `⌘D` or `⌘⇧D` |
| Focus an adjacent pane | `⌥⌘` + arrow key |
| Zoom or restore a pane | `⌘⇧Return` |
| Open settings | `⌘,` |

You can group and copy instances, set memory limits, edit notes, open saved worlds, and watch the live console. Use the instance editor to manage installed mods and screenshots. Browse Modrinth, ATLauncher, FTB and Technic packs from Create Instance.

## Offline profiles and skins

Once you sign in with a Microsoft account that owns Minecraft Java Edition, choose **Accounts → Manage Accounts → Add Offline Profile**. Enter a 3–16 character name using A–Z, a–z, 0–9 or underscores and press Return. Creating a profile keeps your current default. Select the new profile from Accounts to use it for offline play.

To manage skins, select a Microsoft profile in **Manage Accounts** and open **Skins**. Use **Import Skin** for a 64×64 or 64×32 PNG, **URL** for a direct HTTPS image link, or **Player** for a Minecraft username. Select a saved skin to rename it or permanently delete its local file. Sheep protects skins in use by saved profiles.

Choose Classic or Slim and preview the result before choosing **Apply**. **Reset skin** restores the default Minecraft skin. Both actions ask for confirmation before changing the online profile and keep your cape.

## Import and export instances

To copy a pack you already play in the **FTB App**, close the game and choose **Create Instance → FTB App**. Sheep looks for installed packs in the folder configured by the FTB App. If a pack is missing, browse to the folder containing the individual instance folders. Sheep remembers that location.

Search by pack name or sort by Minecraft version or name. Select a pack, edit its name or group if desired, then choose **Import Instance**. Sheep creates an independent copy in its primary instances folder, including saves, mods, playtime and available artwork. It records the Minecraft and supported loader versions for launch. Changes to the copy stay in Sheep.

Only import installations you trust. Mods and Java arguments can affect what runs at launch. Sheep warns when it skips unsupported Java arguments or cannot identify the specified loader. Check the instance settings before launching if you see a warning. Imports containing file links or special files are rejected. FTB Legacy packs and private codes are unsupported.

Choose **Create Instance → Import** to browse for a Prism, MultiMC, PolyMC, Technic or CurseForge ZIP, or a Modrinth client pack (`.mrpack` or `.zip`). You can also paste an absolute file path, a local `file://` URL or a direct HTTPS download link. Sheep suggests a name from the filename. Edit the name or choose a group, then select **Import Instance**. Only import files from sources you trust. Mods can run code when you launch the game.

HTTPS downloads must be direct links up to 2 GiB without redirects. You can cancel during download and while Sheep extracts the archive. If an import fails, correct the path or link and retry. The separate **Import Instance…** and **Import URL…** commands remain available.

CurseForge imports require a local ZIP. For v1 archives, Sheep installs the Minecraft and loader profile and bundled overrides. Sheep does not fetch CurseForge files. If the manifest lists dependencies, open **Instance Folder** and review `curseforge-files.json`. Install required files manually before playing. The list records the original project IDs, file IDs and required flags. It does not track subsequent changes.

Instance ZIPs transfer standard Minecraft and loader versions and the selected game files. Imported instances have a new identity and are independent of the original provider’s update service. Sheep skips server lists, screenshots, custom icons and folders outside the supported categories. Instances with custom launcher components are unsupported. Keep the original if you need a complete backup.

Some local instance ZIPs include a Packwiz installer. Sheep shows the pack host and asks before enabling the installer. Approval lets the bundled JAR run before each game launch and download files. Only approve archives and hosts you trust. Plain HTTP lets others alter those downloads in transit. You can skip setup to keep the included files, but the pack may be incomplete. Sheep discards other imported launch commands.

To share an instance, stop the game, select the instance and choose **Export Instance…**. Choose Instance ZIP, Modrinth (`.mrpack`) or CurseForge ZIP. Select categories, then optionally choose individual files within them. File preview supports up to 5,000 files. Save to a new file outside the instance folder.

Modrinth and CurseForge exports bundle selected files directly as overrides, including mod JARs. Review private information and redistribution permissions before sharing. Sheep does not look up hosted versions. To reimport a Modrinth archive with bundled mods, open it from disk and confirm that you trust its source. For CurseForge you can include the original references from `curseforge-files.json`. In that case, deselect any corresponding local copies to avoid duplicates.

- Sheep includes mods, mod configuration and scripts, resource packs, shader packs, and modpack data by default. **Modpack data** includes recipes and other data packs in `datapacks`, menu assets in `fancymenu_data`, and files in `resources` and `asm`. **Mods** also includes `bin/modpack.jar` and `bin/version.json` when present.
- Select **Game options** to include `options.txt` or **World saves** to include your worlds. Both are off by default.

## Custom themes

Open **Settings → Appearance** to create a color theme, preview an icon pack, or import a Sheep theme ZIP. Put one theme folder in each ZIP.

- For a color theme, save a copy in the editor and use **More → Export Theme** as a starting point. Sheep writes `theme.json` with `"format": "sheep-theme-v1"`. Earlier Sheep themes with `"launcher": {"version": 1}` also load. If you created an older Sheep palette without either marker, add the `format` field to the top-level JSON object.
- For an icon pack, put `sheep-icons.json` beside your artwork folders. For example, `{"name":"Meadow","directories":["scalable","instances"],"inherits":["workspace"]}` searches the listed folders in order for SVG or PNG files, then falls back to the built-in workspace icons. Use `scalable/settings.svg` for the settings icon and `instances/grass.png` for the grass instance icon.

Sheep skips Prism widget themes and `index.theme` icon definitions. Existing files stay on disk.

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

## GitHub Actions

**CI passed** summarizes the checks selected for each ready PR. For branch protection, replace the four previous required checks with this single check. If a selected job fails or unexpectedly skips, the summary identifies the job to inspect.

Open a draft for source checks only. Mark it ready to run the [checks selected from the entire PR diff](.github/scripts/build_risk.py), including deleted and renamed files. Add the `full-build` label to run the macOS build and both linters even on a draft. Removing it restores automatic selection. Unrelated labels leave running checks alone. New PR revisions cancel superseded runs.

| Change on a ready PR | Clippy | Clang-Tidy | macOS bundle |
| --- | --- | --- | --- |
| Documentation only | — | — | — |
| Rust UI or workspace assets | Linux | — | — |
| Rust native integration | macOS | — | Yes |
| C++ backend | — | macOS | Yes |
| Build configuration or unknown inputs | macOS | macOS | Yes |
| CI, Cargo or Clang-Tidy configuration | Both platforms | Both platforms | Yes |

Mixed changes combine the applicable checks. Every run checks the source diff for local identifiers, whitespace errors, conflict markers, workspace comments and formatting. Clippy checks the GPUI client with locked dependencies. Linux uses the `linux-lint` feature and verifies module inclusion. Clang-Tidy checks the Sheep backend and headers plus changed lines elsewhere in C++. Both linters treat warnings as errors.

Pushes to `main` run relevant linters on macOS and verify the app bundle for non-documentation changes. A single merge can reuse a successful PR bundle job for the identical base and Git tree. Missing evidence triggers a fresh build. CI caches Cargo downloads and macOS compiler outputs. Manual dispatch runs all macOS checks. Every Saturday at 05:17 UTC, CI runs the same checks without caches.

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

The launcher code is licensed under [GPL-3.0-only](LICENSE). See [COPYING.md](COPYING.md) for upstream credits and third-party licenses, including work from Prism Launcher, PolyMC, and MultiMC. Prism Launcher’s logo and related assets are licensed under CC BY-SA 4.0.

SheepLauncher ships with empty Microsoft, CurseForge, and Imgur credentials. If you distribute a fork, use your own registrations or leave those integrations disabled. See [CMakeLists.txt](CMakeLists.txt) for the build settings.
