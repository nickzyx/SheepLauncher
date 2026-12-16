# SPDX-License-Identifier: GPL-3.0-only
"""Exercise the shipped CLI against the original signed-in Sheep process in Tart."""
import subprocess
import uuid

from ..accounts.instance_profile import select_instance
from ..instance_management import shortcut_game as game
from ..instance_management.copy import fixture
from ..instance_settings.quick_play import leave_world
from ..instance_settings.window_layout_guards import quit_game
from ..launching.stop import preserve_workspace
from ..modpacks import archives


ENV = r'''
    set -eu
    test -f "$HOME/SheepQA/.guest-only"
    rt="$HOME/SheepQA/runtime"
    exe="$rt/SheepLauncher.app/Contents/MacOS/SheepLauncher"
    export DYLD_FRAMEWORK_PATH="$rt/lib" DYLD_LIBRARY_PATH="$rt/lib"
    export QT_PLUGIN_PATH="$rt/plugins" QT_QPA_PLATFORM_PLUGIN_PATH="$rt/plugins/platforms"
    export SHEEP_DATA_DIR="$HOME/SheepQA/sheep"
    test -x "$exe"
'''


def send(ui, base, arguments, *, rejected=False):
    # All inputs here are test-owned shell fragments. Resolve --profile within
    # Tart and never include the expanded arguments in output or diagnostics.
    command = base + ENV + '\n"$exe" ' + arguments + ' >/dev/null 2>&1'
    try:
        ui.shell(command, timeout=25)
    except subprocess.TimeoutExpired:
        raise AssertionError("Secondary Sheep did not exit after forwarding") from None
    except subprocess.CalledProcessError as exc:
        if rejected and exc.returncode in (1, 2):
            return
        raise AssertionError(f"Secondary Sheep failed with status {exc.returncode}") from None
    if rejected:
        raise AssertionError("Invalid launch arguments were accepted")


def remember(ui, base):
    # Compare the original process pair entirely inside Tart.
    archives.check(ui, base + r'''
        set -C
        /usr/bin/pgrep -x SheepLauncher > "WoolSource/primary-$tag"
        test "$(wc -l < "WoolSource/primary-$tag")" -eq 1
        /usr/bin/pgrep -x sheep-backend > "WoolSource/backend-$tag"
        test "$(wc -l < "WoolSource/backend-$tag")" -eq 1
    ''', "Expected one Sheep frontend and one backend")


def same_process(ui, base):
    if ui.process.poll() is not None:
        raise AssertionError("The primary launcher exited during forwarding")
    archives.check(ui, base + r'''
        /usr/bin/pgrep -x SheepLauncher | cmp -s - "WoolSource/primary-$tag"
        /usr/bin/pgrep -x sheep-backend | cmp -s - "WoolSource/backend-$tag"
    ''', "The primary launcher or backend changed during forwarding")


def visibility(ui, base, hide=False):
    # NSRunningApplication snapshots are refreshed on the AppKit run loop.
    # Use a fresh observer after hiding the target instead of polling a stale object.
    command = base + r'''
        export QA_PID=$(cat "WoolSource/primary-$tag")
        observe() {
            QA_ACTION="$1" osascript -l JavaScript -e '
                ObjC.import("AppKit")
                const env = $.NSProcessInfo.processInfo.environment
                const app = $.NSRunningApplication.runningApplicationWithProcessIdentifier(
                    Number(ObjC.unwrap(env.objectForKey("QA_PID"))))
                if (!ObjC.unwrap(app.executableURL.path).endsWith("/SheepQA/runtime/SheepLauncher.app/Contents/MacOS/SheepLauncher"))
                    throw Error("Unexpected executable")
                if (ObjC.unwrap(env.objectForKey("QA_ACTION")) === "hide") {
                    app.hide
                } else {
                    const hidden = ObjC.unwrap(app.valueForKey("hidden"))
                    const front = $.NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier === app.processIdentifier
                    hidden ? "hidden" : (front ? "active" : "inactive")
                }
            '
        }
    ''' + ('observe hide >/dev/null\nexpected=hidden\n' if hide else 'expected=active\n') + r'''
        for i in {1..40}; do
            if [[ "$(observe check)" == "$expected" ]]; then exit 0; fi
            sleep .1
        done
        exit 65
    '''
    archives.check(ui, command, "Could not hide Sheep" if hide else "Forwarding did not reactivate Sheep")


def activate(ui, app):
    with fixture(ui, app, "shortcut") as base:
        ui.launch(app)
        ax = ui.ax(app)
        # Send during startup, as soon as the primary has entered its runtime.
        archives.check(ui, base + r'''
            for i in {1..200}; do
                if /usr/sbin/lsof -a -c SheepLauncher -t ../.sheep-frontend.lock >/dev/null 2>&1; then exit 0; fi
                sleep .05
            done
            exit 61
        ''', "Primary launcher was not started")
        send(ui, base + 'cd ..\n', '--dir .')
        ax.get_by_id("instance/WoolSource").click(45)
        sidebar = ax.get_by_id("instance-sidebar", name="Selected instance: WoolSource")
        sidebar.wait_until_visible()
        remember(ui, base)
        visibility(ui, base, hide=True)
        send(ui, base, "")
        visibility(ui, base)
        sidebar.wait_until_visible()
        same_process(ui, base)
        # Concurrent senders must both terminate without spawning another owner.
        ui.shell(base + ENV + r'''
            "$exe" --dir "$SHEEP_DATA_DIR/instances/.." >/dev/null 2>&1 & a=$!
            "$exe" >/dev/null 2>&1 & b=$!
            wait "$a"
            wait "$b"
        ''', timeout=25)
        same_process(ui, base)
        sidebar.wait_until_visible()
        send(ui, base, "--launch", rejected=True)
        send(ui, base, "--launch WoolSource --offline ab", rejected=True)
        same_process(ui, base)
        ui.stop(app, menu=False)
        print("Same-root activation retained one frontend, backend and selection", flush=True)


def forward_import(ui, app):
    with archives.sample(ui, app) as (ax, base, key):
        archives.check(ui, base + r'''
            mkdir -p "$dir/overrides/config" "$dir/wrapped/.minecraft/config"
            cp "$src/config/$key" "$dir/overrides/config/"
            cp "$src/config/$key" "$dir/wrapped/.minecraft/config/"
            cp WoolSource/{instance.cfg,mmc-pack.json} "$dir/wrapped/"
            cd "$dir"
            printf '%s' '{"formatVersion":1,"game":"minecraft","versionId":"wool1","name":"Wool Local","files":[],"dependencies":{"minecraft":"1.21.1"}}' > modrinth.index.json
            zip -qr "$key.mrpack" modrinth.index.json overrides
            zip -qr "Wool Pack.zip" wrapped
            printf '%s' '{"schemaVersion":1,"id":"qa_canopy","version":"1.0","name":"QA Canopy","environment":"*","depends":{"fabricloader":"*"}}' > fabric.mod.json
            zip -q Canopy.jar fabric.mod.json
        ''', "Could not build synthetic forwarded archives")
        remember(ui, base)
        cwd = base + 'cd "$dir"\n'
        send(ui, cwd, '--import "Wool Pack.zip" -I "https://example.invalid/Wool.mrpack"')
        dialog = ax.within("creation-dialog")
        print("Awaiting forwarded ZIP import-file-name", flush=True)
        dialog.get_by_id("import-file-name", name="Wool Pack.zip").wait_until_visible(30)
        dialog.get_by_id("import-url-name", name="Instance name").run("value", value="Wool Pack")
        archives.action(dialog, "close-dialog", "Cancel").click()

        # URL contents are deliberately hidden from accessibility. Assert
        # the non-sensitive derived name and availability of the real action.
        def queued_url(stem):
            print(f"Awaiting {stem} import-url-address", flush=True)
            dialog.get_by_id("import-url-address", name="Archive URL").wait_until_visible(25)
            print(f"Checking {stem} import-url-name and confirm-dialog", flush=True)
            dialog.get_by_id("import-url-name", name="Instance name").run("value", value=stem)
            dialog.get_by_id("confirm-dialog", name="Import Instance").wait_until_actionable()

        queued_url("Wool")
        archives.action(dialog, "close-dialog", "Cancel").click()
        ax.get_by_id("creation-dialog").expect_absent()
        send(ui, cwd, '-I "sheeplauncher://import?url=https%3A%2F%2Fexample.invalid%2FNext.zip"')
        queued_url("Next")
        archives.action(dialog, "close-dialog", "Cancel").click()
        ax.get_by_id("creation-dialog").expect_absent()
        # Force LaunchServices to start a fresh process with an Apple event
        # while the original launcher owns the data root.
        archives.check(ui, cwd + ENV + r"""
            /usr/bin/open -n -W -a "$rt/SheepLauncher.app" --env "SHEEP_DATA_DIR=$SHEEP_DATA_DIR" \
                --env "DYLD_FRAMEWORK_PATH=$rt/lib" --env "DYLD_LIBRARY_PATH=$rt/lib" \
                --env "QT_PLUGIN_PATH=$rt/plugins" --env "QT_QPA_PLATFORM_PLUGIN_PATH=$rt/plugins/platforms" \
                "sheeplauncher://import?url=https%3A%2F%2Fexample.invalid%2FNative.zip"
        """, "LaunchServices could not forward the synthetic URL")
        queued_url("Native")
        archives.action(dialog, "close-dialog", "Cancel").click()
        ax.get_by_id("creation-dialog").expect_absent()
        same_process(ui, base)
        print("Queued local and URL imports and native launcher URL cancelled", flush=True)
        print("Awaiting exact forwarded Modrinth project selection", flush=True)
        send(ui, cwd, "-I 'modrinth://modpack/%42YfVnHa7/'")
        dialog.get_by_id("creation-source/modrinth", name="Modrinth, selected").wait_until_visible(25)
        dialog.get_by_id("pack-project-name", name="Simply Optimized").wait_until_visible(50)
        dialog.get_by_id("pack-version/0").wait_until_actionable(45)
        dialog.get_by_id("confirm-dialog", name="Create Instance").wait_until_actionable(45)
        archives.action(dialog, "close-dialog", "Cancel").click()
        ax.get_by_id("creation-dialog").expect_absent()
        send(ui, cwd, "-I 'modrinth://modpack//sop'")
        ax.get_by_id(
            "launcher-error", name="Unsupported Modrinth link. Use modrinth://modpack/<project>."
        ).wait_until_visible()
        ax.get_by_id("creation-dialog").expect_absent()
        print("Awaiting forwarded resource-target-file", flush=True)
        send(ui, cwd, "Canopy.jar")
        resource = ax.within("resource-target-dialog")
        resource.get_by_id("resource-target-file", name="mod · Canopy.jar").wait_until_visible(30)
        resource.get_by_id("resource-target-cancel", name="Cancel").click()
        ax.get_by_id("resource-target-dialog").expect_absent()
        archives.unchanged(ui, base)
        archives.check(ui, base + 'test ! -e "$src/mods/Canopy.jar"', "Cancel installed a resource")
        same_process(ui, base)
        print("Awaiting forwarded mrpack import-file-name", flush=True)
        send(ui, cwd, '"$key.mrpack"')
        dialog.get_by_id("import-file-name", name=key + ".mrpack").wait_until_visible(30)
        dialog.get_by_id("import-url-name", name="Instance name").run("value", value=key)
        same_process(ui, base)
        archives.action(dialog, "confirm-dialog", "Import Instance").click()
        archives.persisted(ui, app, ax, base, key, mrpack=True)


def forward_launch(ui, app):
    with preserve_workspace(ui, app) as root:
        base = root + r'''
            cfg=WoolSource/instance.cfg
            log=WoolSource/.minecraft/logs/latest.log
            world="WoolSource/.minecraft/saves/New World"
            test -f "WoolSource/$tag" && test ! -L "$cfg" || exit 61
        '''
        archives.check(ui, base + r'''
            printf 'OverrideConsole=true\nShowConsole=false\nShowConsoleOnError=false\n' >> "$cfg"
            test ! -e "$log" && test ! -e "$world"
        ''', "Launch fixture was not fresh")
        ax = select_instance(ui, app)
        remember(ui, base)
        for command, message in (
            ("--launch qa-no-instance", "Launch instance not found."),
            ("-l WoolSource -a qa" + uuid.uuid4().hex[:13], "Launch profile not found."),
            ("--launch WoolSource --world qa-no-save", "Choose an existing world in this instance's saves folder."),
        ):
            send(ui, base, command)
            ax.get_by_id("launcher-error", name=message).wait_until_visible(25)
            same_process(ui, base)
            archives.check(ui, base + 'test ! -e "$log"', "Invalid forwarding started Minecraft")
        print("Missing instance, profile and save rejected in the original window", flush=True)

        # Only the guest resolves and compares the secondary profile name.
        game.mark_launch(ui, base)
        send(ui, base + game.profile_settings(True), '--launch WoolSource --profile "$player"')
        game.wait_for(ui, base, r'''grep -q 'Setting user: ' "$log" &&
            /usr/sbin/lsof -a -c java -t "$log" 2>/dev/null | grep -q .''',
                      "Forwarded profile launch did not start Minecraft", 600, starting=True)
        ui.wait("Singleplayer", timeout=180)
        game.check_player(ui, base, True)
        same_process(ui, base)
        print("Forwarded profile matched the running game", flush=True)
        game.create_world(ui)
        joined = r'''test -s "$world/level.dat" && grep -q 'joined the game' "$log" &&
            /usr/sbin/lsof -a -c java -t "$world/session.lock" 2>/dev/null | grep -q .'''
        game.wait_for(ui, base, joined, "The synthetic world did not start", 240)
        leave_world(ui, base)
        quit_game(ui, base)
        ax.get_by_id("instance/WoolSource").wait_until_visible(30)
        archives.check(ui, base + 'mv "$log" "WoolSource/first-$tag.log"', "Could not isolate initial game log")

        name = "qa" + uuid.uuid4().hex[:12]
        game.mark_launch(ui, base)
        send(ui, base, f'-l WoolSource -w "New World" -o {name}')
        game.wait_for(ui, base, joined, "The forwarded world was not entered and locked", 240, starting=True)
        same_process(ui, base)
        archives.check(ui, base + f'''grep -q 'Setting user: {name}$' "$log"''',
                       "The forwarded world did not use the temporary player")
        leave_world(ui, base)
        quit_game(ui, base)
        ax.get_by_id("instance/WoolSource").wait_until_visible(30)
        print("Offline name, forwarded world and save lock release confirmed", flush=True)

        # The server has priority over an invalid world. Only use a closed
        # loopback port in the guest and never join a public server.
        archives.check(ui, base + r'''
            mv "$log" "WoolSource/world-$tag.log"
            ! /usr/sbin/lsof -nP -iTCP:1 -sTCP:LISTEN -t >/dev/null 2>&1 || exit 62
        ''', "Loopback fixture unavailable")
        game.mark_launch(ui, base)
        send(ui, base, f'--launch WoolSource --world qa-no-save --server 127.0.0.1:1 --offline {name}')
        game.wait_for(ui, base, r'''grep -Eq 'Connecting to 127\.0\.0\.1, 1$' "$log" &&
            /usr/sbin/lsof -a -c java -t "$log" 2>/dev/null | grep -q .''',
                      "The forwarded launch did not target the synthetic loopback server", 180, starting=True)
        same_process(ui, base)
        archives.check(ui, base + r'''
            /usr/sbin/lsof -a -c java -t "$log" > "WoolSource/owner-$tag"
            test "$(wc -l < "WoolSource/owner-$tag")" -eq 1
        ''', "Expected one Minecraft process")
        ax.get_by_id("toggle-instance-sidebar", name="Show Instance Sidebar").click(20)
        ax.get_by_id("sidebar-stop", name="Stop Game").click(20)
        ax.within("stop-game-dialog").get_by_id("stop-game-confirm").click()
        game.wait_for(ui, base, r'''! /usr/sbin/lsof -a -c java -t "$log" >/dev/null 2>&1 &&
            ! kill -0 "$(head -1 "WoolSource/owner-$tag")" 2>/dev/null''', "Game did not exit", 60)
        ax.get_by_id("instance/WoolSource").wait_until_visible(30)
        same_process(ui, base)
        ui.stop(app, menu=False)
        archives.check(ui, base + r'''
            ! grep -Eq '^(InstanceAccountId|JoinWorldOnLaunch|JoinServerOnLaunchAddress)=.' "$cfg" || exit 63
            test -s "$world/level.dat"
        ''', "Forwarding changed instance preferences or removed the synthetic world")
        print("Loopback server took precedence and the game exited", flush=True)
