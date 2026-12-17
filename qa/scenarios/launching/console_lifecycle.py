# SPDX-License-Identifier: GPL-3.0-only
"""Verify when a signed-in instance's Logs window opens, stays open, and closes."""

import time

from ax import AXError

from . import expect_console_diagnostic
from .restart import command_fixture, release_command, wait_for_marker
from .stop import preserve_workspace
from ..accounts.instance_profile import select_instance
from ..instance_management import shortcut_game as game
from ..instance_settings.window_layout_guards import fixture_paths, launch
from ..instance_settings.window_size import guest_check
from ..launcher_settings.console_settings import search_console


FAILURE = "Pre-Launch command failed with code 72."


def expect_stays_closed(console):
    # Opening the editor window is asynchronous, including after the launch
    # button becomes actionable again. Sample throughout that transition.
    deadline = time.monotonic() + 3
    while True:
        console.expect_absent(timeout=0)
        if time.monotonic() >= deadline:
            return
        time.sleep(.25)


def held_failure(ui, app, *, show_launch, show_error):
    script = '''
IFS= read -r release < qa-gate
touch qa-console-failed
exit 72
'''
    # command_fixture supplies both console flags as false. Replace those lines
    # in the tagged fixture before Sheep starts so duplicate keys cannot mask a case.
    setup = f'''
        mkfifo .minecraft/qa-gate
        sed -i '' -e 's/^ShowConsole=false$/ShowConsole={str(show_launch).lower()}/' \\
            -e 's/^ShowConsoleOnError=false$/ShowConsoleOnError={str(show_error).lower()}/' instance.cfg
        printf '%s\\n' 'AutoCloseConsole=true' >> instance.cfg
        mkdir patches
        cat > patches/net.minecraft.json <<'JSON'
{{"formatVersion":1,"uid":"net.minecraft","name":"Minecraft","version":"1.20.1","compatibleJavaMajors":[17]}}
JSON
    '''
    with command_fixture(ui, app, script, extra_setup=setup) as (base, ax):
        console = ax.get_by_id("console-search")
        console.expect_absent()
        launch_button = ax.get_by_id("sidebar-launch", name="Launch")
        launch_button.click()
        wait_for_marker(ui, base,
                        'test -s .minecraft/qa-attempts && kill -0 "$(head -1 .minecraft/qa-attempts)" 2>/dev/null',
                        "The signed-in launch did not reach the held pre-launch command.")
        try:
            if show_launch:
                console.wait_until_visible(30)
            else:
                expect_stays_closed(console)
        finally:
            release_command(ui, base)
        wait_for_marker(ui, base, '''test -f .minecraft/qa-console-failed &&
            ! kill -0 "$(head -1 .minecraft/qa-attempts)" 2>/dev/null''',
                        "The released pre-launch command did not complete and exit.", timeout=60)
        guest_check(ui, base + '''
            test "$(wc -l < .minecraft/qa-attempts)" -eq 1
            test ! -e .minecraft/logs/latest.log
        ''', "The fixture did not complete one failed command without starting Minecraft")
        if show_launch or show_error:
            console.wait_until_visible(30)
            search_console(ax, "[Launcher] " + FAILURE, True)
        else:
            launch_button.wait_until_actionable(60)
            expect_stays_closed(console)
            expect_console_diagnostic(ax, FAILURE)
        print(f"Held launch and command failure verified with ShowConsole={show_launch}, "
              f"ShowConsoleOnError={show_error}, AutoCloseConsole=True", flush=True)


def show_on_launch(ui, app):
    for enabled in (False, True):
        held_failure(ui, app, show_launch=enabled, show_error=False)


def show_on_error(ui, app):
    for enabled in (False, True):
        held_failure(ui, app, show_launch=False, show_error=enabled)


def editor_window_state(base):
    # The guest AX driver traverses only the focused window. The existing
    # native bounds helper can detect the fixture editor even behind the library.
    return base + '''
        if "$HOME/SheepQA/runtime/window-bounds" editor-close >/dev/null; then
            echo open
        else
            test "$?" -eq 9 || exit 1
            echo closed
        fi
    '''


def wait_for_editor_close(ui, editor_state):
    deadline = time.monotonic() + 30
    while time.monotonic() < deadline:
        if guest_check(ui, editor_state, "Could not inspect the native editor window") == "closed":
            return
        time.sleep(.25)
    raise TimeoutError("The Logs window remained open after a clean exit.")


def quit_from_title(ui, base):
    from ..modpacks.import_launch import click, labels, menu, request_client_quit

    clean_exit = r'''grep -q 'Stopping!' "$log" && ! /usr/sbin/lsof -t "$log" >/dev/null 2>&1'''
    failure = "Minecraft did not record a clean shutdown and release its fixture log."
    for _ in range(2):
        point = menu(labels(ui))
        if point is None:
            break
        # Re-read the title screen before each click. The first press can
        # focus the embedded game without dispatching the Quit Game action.
        click(ui, point)
        try:
            game.wait_for(ui, base, clean_exit, failure, 8)
            return "visual Quit Game"
        except TimeoutError:
            pass
    # The title and player were already verified. A covered or unfocused game
    # can be asked to quit normally via its confirmed log and cwd owner.
    method = "visual Quit Game"
    if guest_check(ui, base + r'''
        if test -f "$log" && test ! -L "$log" && ! grep -q 'Stopping!' "$log"; then echo playing; fi
    ''', "Could not verify the fixture game shutdown state") == "playing":
        request_client_quit(ui, base)
        method = "normal macOS Quit for the fixture Java client"
    game.wait_for(ui, base, clean_exit, failure, 60)
    return method


def auto_close(ui, app):
    for enabled in (False, True):
        with preserve_workspace(ui, app) as root:
            base = fixture_paths(root)
            guest_check(ui, base + f'''
                printf '%s\\n' 'OverrideConsole=true' 'ShowConsole=true' 'ShowConsoleOnError=false' \\
                    'AutoCloseConsole={str(enabled).lower()}' 'OverrideMiscellaneous=true' \\
                    'CloseAfterLaunch=false' 'QuitAfterGameStop=false' >> "$cfg"
            ''', "Could not configure the tagged console auto-close preference")
            ax = select_instance(ui, app)
            console = ax.get_by_id("console-search")
            console.expect_absent()
            editor_state = editor_window_state(base)
            launch(ui, ax, base)
            try:
                if guest_check(ui, editor_state, "Could not inspect the native editor window") != "open":
                    raise AssertionError("The active fixture Logs editor was missing from the native window list.")
            finally:
                quit_method = quit_from_title(ui, base)

            if enabled:
                wait_for_editor_close(ui, editor_state)
                ax.get_by_id("instance/WoolSource").wait_until_visible(30)
                console.expect_absent(30)
                ax.get_by_id("editor-nav-Minecraft").expect_absent()
                ax.get_by_id("sidebar-logs").click()
                console.wait_until_visible(30)
            else:
                try:
                    console.wait_until_visible(3)
                except AXError as error:
                    if error.reason != "missing":
                        raise
                    # Cycle between existing Sheep windows without opening Logs.
                    ui.key("meta-`")
                    console.wait_until_visible(15)
                if guest_check(ui, editor_state, "Could not inspect the native editor window") != "open":
                    raise AssertionError("The fixture Logs editor closed with auto-close disabled.")
            search_console(ax, "[Launcher] WoolSource closed.", True)
            print(f"Signed-in title screen and clean exit verified with AutoCloseConsole={enabled} "
                  f"using {quit_method}", flush=True)
