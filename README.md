# SheepLauncher

SheepLauncher is a Minecraft Java Edition launcher for macOS. You can run two instances side by side in one window, move between them with keyboard shortcuts, and keep other instances open in tabs. Each game runs in its own JVM.

Choose **Accounts → Manage Accounts → Add Account** to sign in with Microsoft. Scan the QR code or open the link and enter the displayed code. Use the Accounts menu to switch profiles or choose Minecraft Demo. Skin and cape previews are local and leave your online appearance unchanged.

SheepLauncher is an independent fork of [Prism Launcher](https://prismlauncher.org/). The Prism Launcher project is unaffiliated with SheepLauncher and does not endorse it.

## Using the workspace

Choose **Add Instance** to create a vanilla instance, or **Import Modrinth Pack** to open a local `.mrpack` file. To play side by side, launch one instance, press `⌘D` to split the pane, then launch a different instance in the new pane.

| Action | Default shortcut |
| --- | --- |
| Open the command palette | `⌘⇧P` |
| Open a new tab | `⌘T` |
| Split right or down | `⌘D` or `⌘⇧D` |
| Focus an adjacent pane | `⌥⌘` + arrow key |
| Zoom or restore a pane | `⌘⇧Return` |
| Open settings | `⌘,` |

You can group and copy instances, set memory limits, edit notes, open saved worlds, and watch the live console. The instance editor also lists installed mods and screenshots. The mod list is read-only, and online modpack browsing is still in development.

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

## Local quality checks

With Git 2.54 or newer, run these commands once in a trusted clone. They add the local checks alongside existing hooks. The registrations apply to all worktrees and skip branches without the Sheep quality helpers.

```sh
brew install llvm
rustup component add rustfmt clippy
git config --local hook.sheep-index.command 'test ! -f .githooks/quality.py || .githooks/pre-commit'
git config --local hook.sheep-index.event pre-commit
git config --local hook.sheep-push.command 'test ! -f .githooks/quality.py || .githooks/pre-push'
git config --local hook.sheep-push.event pre-push
```

Pre-commit checks the staged diff for local identifiers, whitespace errors and conflict markers. It enforces the workspace comment policy, runs rustfmt on staged Rust files and checks changed C++ lines with clang-format. It leaves partial staging intact.

Pre-push runs Clippy for Rust changes and Clang-Tidy on changed C++ lines. Build the backend with Ninja first so Clang-Tidy can read `build/sheep/compile_commands.json`. Set `SHEEP_BUILD_DIR` for a different build directory. The Cargo-built Objective-C files and their headers are outside this compilation database. For a new branch, the hook compares against the common ancestor with the remote's `main` branch when available.

## GitHub Actions

The macOS workflow builds the Sheep backend, Java helpers and GPUI client, then checks the app bundle. CodeQL scans C/C++, Rust, Java, Python and GitHub Actions on pull requests, pushes to main and a weekly schedule. Tests stay local. The inherited workflows are archived in `.github/disabled-workflows`. No workflow signs, publishes or releases the application.

## How it works

- The [Rust GPUI client](launcher/minecraft-workspace) draws the workspace and manages tabs, panes, themes, and keybindings. A [native macOS agent](launcher/minecraft-workspace/src/game_window_agent.m) in each JVM positions the game window and coordinates keyboard focus.
- The [C++/Qt backend](launcher/sheep) runs Prism’s launcher logic in a separate process without a visible Qt interface. It manages the instance library, Java runtimes, downloads, and game processes.
- The two processes communicate over a private Unix socket using JSON-RPC 2.0. The backend sends progress, prompts, logs, and exit status to the client.

By default, SheepLauncher stores data under `~/Library/Application Support/Minecraft Workspace/Sheep/`. The `workspace/` directory holds GPUI preferences and `prism/` holds instances, saves, and downloads. This keeps SheepLauncher separate from an existing Prism Launcher installation. To use a different game library, set `SHEEP_DATA_DIR` to an absolute path dedicated to SheepLauncher.

## License and credits

The launcher code is licensed under [GPL-3.0-only](LICENSE). See [COPYING.md](COPYING.md) for upstream credits and third-party licenses, including work from Prism Launcher, PolyMC, and MultiMC. Prism Launcher’s logo and related assets are licensed under CC BY-SA 4.0.

SheepLauncher ships with empty Microsoft, CurseForge, and Imgur credentials. If you distribute a fork, use your own registrations or leave those integrations disabled. See [CMakeLists.txt](CMakeLists.txt) for the build settings.
