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

You can group and copy instances, set memory limits, edit notes, open saved worlds, and watch the live console. The instance editor also lists installed mods and screenshots. The mod list is read-only, and online modpack browsing is still in development.

## Import and export instances

Choose **Import Instance…** and select a local Prism or MultiMC instance ZIP or a Modrinth `.mrpack`. Sheep creates a new instance using the archive’s filename. Only import files from sources you trust. Mods can run code when you launch the game.

Instance ZIPs transfer standard Minecraft and loader versions and the selected game files. Imported instances have a new identity and are independent of the original provider’s update service. Sheep skips server lists, screenshots, custom icons, launcher commands, and folders outside the supported categories. Instances with custom launcher components are unsupported. Keep the original if you need a complete backup.

To share an instance, stop the game, select the instance and choose **Export Instance…**. Select the categories to include and save to a new ZIP file. Review configuration files for private information before sharing.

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

Agents opening a pull request can request a full build by applying the `full-build` label. Adding it starts a run immediately. Leave it on for subsequent updates. Removing it restores automatic selection. Each workflow cancels superseded runs on the same ref.

These checks run on pull requests, pushes to `main` and manual dispatches.

- **macOS** checks the diff for local identifiers, whitespace errors, conflict markers and workspace comments. It runs rustfmt on changed Rust files and clang-format on changed C++ lines.
- **Clippy** checks the entire GPUI client with the locked Cargo dependencies and treats warnings as errors.
- **Clang-Tidy** checks the entire Sheep backend, including its headers, and changed lines in the remaining C++ code. Warnings fail the check.

Both linters run on Ubuntu for ordinary PRs. High-risk PRs, the `full-build` label, pushes to `main` and manual runs select macOS. PRs changing CI scripts, workflows, Clang-Tidy configuration, Cargo manifests, locks or Rust build scripts also test the Linux jobs. The primary checks keep their names on either OS.

On Linux, Clippy uses the `linux-lint` feature to check the Rust client modules and verifies their inclusion in Cargo’s dependency files. This mode is for linting only. It omits the native game window binary and uses the Linux exclusive rename API. Clang-Tidy uses a Linux Qt compilation database. Apple frameworks, Metal compilation and macOS-specific conditional code still need the macOS jobs.

The **macOS build** job compiles the backend, Java helpers and GPUI client and verifies the development app bundle. It runs on every push to `main` and manual macOS dispatch. On PRs it runs for `full-build` or changes to [high-risk paths](.github/scripts/build_risk.py), including build configuration, CI scripts, native dependencies, C++ sources, Rust integration code, Metal, macOS and packaging. The comparison covers the entire PR against the merge commit's first parent, including deletions and both sides of moves.

For branch protection, require the source check, `clippy`, `clang-tidy` and `macOS build` together. GitHub accepts the skipped build job on low-risk PRs. Create the `full-build` label and grant opening agents permission to apply it.

**CodeQL** scans Actions, C/C++, Java, Python and Rust on pushes to `main`, Mondays at 06:23 UTC and manual dispatch. Disable GitHub's CodeQL default setup when enabling this workflow to avoid conflicting uploads. Keep CodeQL out of required PR checks.

Review sensitive material before pushing because Actions runs after commits reach GitHub. Application tests stay local. Release packaging, signing and publishing remain disabled in CI. Inherited workflows are archived in `.github/disabled-workflows`.

## How it works

- The [Rust GPUI client](launcher/minecraft-workspace) draws the workspace and manages tabs, panes, themes, and keybindings. A [native macOS agent](launcher/minecraft-workspace/src/game_window_agent.m) in each JVM positions the game window and coordinates keyboard focus.
- The [C++/Qt backend](launcher/sheep) runs Prism’s launcher logic in a separate process without a visible Qt interface. It manages the instance library, Java runtimes, downloads, and game processes.
- The two processes communicate over a private Unix socket using JSON-RPC 2.0. The backend sends progress, prompts, logs, and exit status to the client.

By default, SheepLauncher stores data under `~/Library/Application Support/Minecraft Workspace/Sheep/`. The `workspace/` directory holds GPUI preferences and `prism/` holds instances, saves, and downloads. This keeps SheepLauncher separate from an existing Prism Launcher installation. To use a different game library, set `SHEEP_DATA_DIR` to an absolute path dedicated to SheepLauncher.

## License and credits

The launcher code is licensed under [GPL-3.0-only](LICENSE). See [COPYING.md](COPYING.md) for upstream credits and third-party licenses, including work from Prism Launcher, PolyMC, and MultiMC. Prism Launcher’s logo and related assets are licensed under CC BY-SA 4.0.

SheepLauncher ships with empty Microsoft, CurseForge, and Imgur credentials. If you distribute a fork, use your own registrations or leave those integrations disabled. See [CMakeLists.txt](CMakeLists.txt) for the build settings.
