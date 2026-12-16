# SPDX-License-Identifier: GPL-3.0-only
"""Verify the embedded game-only presentation and launcher restoration."""

import time

from ..accounts.instance_profile import select_instance
from ..launching.stop import preserve_workspace
from .window_layout_guards import fixture_paths, launch, quit_game, set_dimensions
from .window_size import guest_check, launcher_bounds, open_settings, save


def check_running_layout(ui, base, expected_host):
    expected_width, expected_height = map(int, expected_host.split())
    command = base + r'''
        pid=$(/usr/sbin/lsof -a -c java -t "$log" 2>/dev/null | sort -u)
        [[ "$pid" =~ ^[0-9]+$ ]]
        "$HOME/SheepQA/runtime/window-bounds" "$pid"
    '''
    deadline = time.monotonic() + 20
    while time.monotonic() < deadline:
        result = guest_check(ui, command, "Could not query the visible embedded game window")
        if (len(result.split()) == 2 and all(part.isdigit() for part in result.split())
                and tuple(map(int, result.split())) == (expected_width - 2, expected_height - 45)):
            if launcher_bounds(ui, base) != expected_host:
                raise AssertionError("The game-only presentation resized the host window.")
            return
        time.sleep(.5)
    raise AssertionError("The selected game did not fill the space below the compact title bar.")


def quit_after_layout_change(ui, base):
    # After a split is restored, the first click can just focus the resized client.
    from ..modpacks.import_launch import click, labels, menu, request_client_quit

    deadline = time.monotonic() + 75
    retry = 0
    while time.monotonic() < deadline:
        state = ui.shell(base + r"""
            test -f "$log" && test ! -L "$log" || exit 84
            if grep -q 'Stopping!' "$log"; then
                if ! /usr/sbin/lsof -t "$log" >/dev/null 2>&1; then echo stopped; fi
            elif /usr/sbin/lsof -a -c java -t "$log" 2>/dev/null | grep -q .; then
                echo playing
            fi
        """)
        if state == "stopped":
            return
        if state == "playing" and time.monotonic() >= retry:
            point = menu(labels(ui))
            if point:
                if retry and time.monotonic() > deadline - 56:
                    request_client_quit(ui, base)
                    continue
                click(ui, point)
                retry = time.monotonic() + 6
                print("Pressed Quit Game on the current title screen.", flush=True)
        time.sleep(.5)
    raise TimeoutError("Minecraft did not exit cleanly after the layout change.")


def check_local(ui, app):
    with preserve_workspace(ui, app) as root:
        base = fixture_paths(root) + '\nowner="WoolSource/owner-$tag"\n'
        set_dimensions(ui, base, 700, 440)
        ui.shell(base + r'''
            ! grep -iqx 'QuitAfterGameStop=true' ../sheeplauncher.cfg || exit 81
            ! grep -iqx 'CloseAfterLaunch=true' ../sheeplauncher.cfg || exit 82
            sed -i '' -e '/^OverrideMiscellaneous=/d' -e 's/^QuitAfterGameStop=false/QuitAfterGameStop=true/' "$cfg"
        ''')
        ax = select_instance(ui, app)
        open_settings(ax)[0].expect_checked()
        hide = ax.get_by_id("instance-hide-launcher", name="Hide the launcher when the game opens")
        hide.wait_until_actionable()
        if not {"AXCheckBox", "id", "AXPress"}.issubset(hide.inspect()):
            raise AssertionError("Expected an identified, actionable Hide Launcher switch.")
        hide.click()
        hide.expect_checked()
        ax.get_by_id("revert-settings", name="Revert").click()
        ax.get_by_id("save-settings").expect_disabled()
        hide.click()
        hide.expect_checked()
        save(ax)
        ui.stop(app, menu=False)
        guest_check(ui, base + 'grep -iqx CloseAfterLaunch=true "$cfg"', "Hide Launcher was not persisted")

        ui.shell(base + r'''
            grep -iqx 'OverrideMiscellaneous=true' "$cfg"
            ! grep -iqx 'QuitAfterGameStop=true' "$cfg" || exit 83
            sed -i '' -e '/^OverrideWindow=/d' -e 's/^MinecraftWinHeight=.*/MinecraftWinHeight=377/' "$cfg"
        ''')
        print("Hide QA initial override saved", flush=True)
        ax = select_instance(ui, app)
        override, width, height = open_settings(ax)
        override.expect_checked()
        hide.expect_checked()
        width.fill("713")
        save(ax)
        ui.stop(app, menu=False)
        ui.shell(base + r'''
            grep -iqx 'OverrideWindow=true' "$cfg"
            grep -qx 'MinecraftWinWidth=713' "$cfg"
            grep -iqx 'CloseAfterLaunch=true' "$cfg"
            ! grep -qx 'MinecraftWinHeight=377' "$cfg" || exit 84
        ''')
        print("Hide QA reverse override saved", flush=True)
        ax = select_instance(ui, app)
        open_settings(ax)
        hide.expect_checked()
        ui.stop(app, menu=False)

        for restore_manually in (True, False):
            ax = select_instance(ui, app)
            ax.get_by_id("split_pane_right", name="Split Right").click()
            library = ax.get_by_id("pane/0/instance/WoolSource")
            library.wait_until_visible()
            ax.get_by_id("pane/1/instance/WoolSource").click()
            ax.get_by_id("instance-sidebar", name="Selected instance: WoolSource").wait_until_visible()
            bounds = launcher_bounds(ui, base)
            print("Hide QA split launch", restore_manually, flush=True)
            launch(ui, ax, base)
            presentation = ax.get_by_id("game-only-presentation", name="Game-only view")
            presentation.wait_until_visible(30)
            button = ax.get_by_id("game-only-show-launcher", name="Show Launcher")
            button.wait_until_actionable()
            if not {"AXButton", "id", "AXPress"}.issubset(button.inspect()):
                raise AssertionError("Expected an identified, actionable launcher restoration control.")
            ax.get_by_id("new-tab").expect_absent()
            library.expect_absent()
            check_running_layout(ui, base, bounds)
            print("Hide QA split layout verified", flush=True)

            if restore_manually:
                guest_check(ui, base + r'''
                    set -C
                    /usr/sbin/lsof -a -c java -t "$log" > "$owner"
                    test "$(wc -l < "$owner")" -eq 1
                ''', "Could not record the disposable game's process in the guest")
                button.click()
                presentation.expect_absent()
                ax.get_by_id("new-tab").wait_until_visible()
                library.wait_until_visible()
                guest_check(ui, base + r'''
                    test "$(cat "$owner")" = "$(/usr/sbin/lsof -a -c java -t "$log" 2>/dev/null | sort -u)"
                ''', "Restoring the launcher stopped or replaced the embedded client")
                ui.wait("Quit Game")

            print("Hide QA quitting game", flush=True)
            quit_after_layout_change(ui, base)
            presentation.expect_absent(20)
            ax.get_by_id("new-tab").wait_until_visible(20)
            ax.get_by_id("instance/WoolSource").wait_until_visible(20)
            ui.stop(app, menu=False)
            if restore_manually:
                guest_check(ui, base + 'mv "$log" "WoolSource/manual-$tag.log"',
                            "Could not rotate the disposable game log")


def exercise(ui, app):
    if not hasattr(ui, "hide_result"):
        try:
            check_local(ui, app)
        except (AssertionError, RuntimeError, TimeoutError) as error:
            ui.hide_result = error
            raise
        ui.hide_result = True
    elif ui.hide_result is not True:
        raise ui.hide_result


def inherited(ui, app):
    from ..launcher_settings import open_page
    from ..java.instance_memory_notice import expect_unchecked
    with preserve_workspace(ui, app) as root:
        base = fixture_paths(root) + r'''
            prefs=../sheeplauncher.cfg
            saved=WoolSource/visibility-$tag
            test -f "$prefs" && test ! -L "$prefs" && test ! -L "$saved" || exit 85
        '''
        ui.shell(base + r'''
            test ! -e "$saved"
            sed -n '/^CloseAfterLaunch=/p' "$prefs" > "$saved"
            ! grep -Eq '^(CloseAfterLaunch|OverrideMiscellaneous)=' "$cfg" || exit 86
        ''')
        try:
            ax = select_instance(ui, app)
            open_page(ui, app, "Minecraft")
            button = ax.get_by_id("preferences-hide-launcher", name="Hide the launcher when the game opens")
            button.wait_until_actionable()
            if not {"AXCheckBox", "id", "AXPress"}.issubset(button.inspect()):
                raise AssertionError("Missing global Hide Launcher accessibility traits")
            expect_unchecked(button)
            button.click()
            button.expect_checked()
            ui.stop(app, menu=False)
            ui.shell(base + 'grep -iqx CloseAfterLaunch=true "$prefs"')
            print("Hide QA global saved", flush=True)
            ax = select_instance(ui, app)
            launch(ui, ax, base)
            ax.get_by_id("game-only-presentation", name="Game-only view").wait_until_visible()
            ax.get_by_id("new-tab").expect_absent()
            check_running_layout(ui, base, launcher_bounds(ui, base))
            quit_game(ui, base)
            ax.get_by_id("game-only-presentation", name="Game-only view").expect_absent(20)
            ax.get_by_id("new-tab").wait_until_visible()
            ui.stop(app, menu=False)
            ui.shell(base + '''! grep -iqx 'OverrideMiscellaneous=true' "$cfg" || exit 87''')
        finally:
            if ui.process and ui.process.poll() is None:
                ui.stop(app, menu=False)
            ui.shell(base + r'''
                test -f "$saved"
                sed -i '' '/^CloseAfterLaunch=/d' "$prefs"
                cat "$saved" >> "$prefs"
                sed -n '/^CloseAfterLaunch=/p' "$prefs" | cmp -s "$saved" - || exit 88
            ''')
            print("Hide QA global restored", flush=True)
