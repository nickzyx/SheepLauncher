# SPDX-License-Identifier: GPL-3.0-only
"""Restart a held pre-launch command and verify its replacement in the guest."""
import time
from contextlib import contextmanager

from ax import AXError

from . import expect_console_diagnostic, expect_quiet_abort
from ..accounts.instance_profile import select_instance
from ..instance_management.copy import fixture
from ..instance_settings.command_variables import guest_check
from ..modpacks.archives import held_fixture_backend


def wait_for_marker(ui, base, condition, failure, timeout=180):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if ui.shell(base + f'\nif {condition}; then echo ready; fi') == "ready":
            return
        time.sleep(1)
    raise TimeoutError(failure)


def release_command(ui, base):
    guest_check(ui, base + r'''
        /usr/bin/perl -e 'alarm 5; open my $fifo, ">", $ARGV[0] or die; print $fifo "continue\n"; close $fifo or die' .minecraft/qa-gate
    ''', "Could not release the held pre-launch command.")


@contextmanager
def command_fixture(ui, app, script, *, extra_setup=""):
    with fixture(ui, app, "shortcut_game") as root:
        base = root + '''
            test ! -L WoolSource && test -f "WoolSource/$tag"
            cd WoolSource
        '''
        guest_check(ui, base + '''
            cat > .minecraft/qa-prelaunch.sh <<'SCRIPT'
#!/bin/sh
set -eu
printf '%s\n' "$$" >> qa-attempts
''' + script + '''
SCRIPT
            printf '%s\n' 'OverrideCommands=true' 'PreLaunchCommand=/bin/sh qa-prelaunch.sh' \
                'OverrideConsole=true' 'ShowConsole=false' 'ShowConsoleOnError=false' >> instance.cfg
        ''' + extra_setup, "Could not configure the disposable pre-launch command.")
        try:
            yield base, select_instance(ui, app)
        finally:
            if ui.process and ui.process.poll() is None:
                ui.stop(app, menu=False)
            guest_check(ui, base + '''
                if test -f .minecraft/qa-attempts; then
                    while read -r pid; do
                        if kill -0 "$pid" 2>/dev/null; then exit 1; fi
                    done < .minecraft/qa-attempts
                fi
                test ! -e .minecraft/logs/latest.log
            ''', "The disposable command survived launcher shutdown or reached a game process.")


def show_sidebar(ax):
    try:
        ax.get_by_id("instance-sidebar", name="Selected instance: WoolSource").wait_until_visible(0)
    except AXError as error:
        if error.reason != "missing":
            raise
        ax.get_by_id("toggle-instance-sidebar", name="Show Instance Sidebar").click()
        ax.get_by_id("instance-sidebar", name="Selected instance: WoolSource").wait_until_visible()


def focus_surface(ax, surface):
    if surface == "editor":
        try:
            ax.get_by_id("editor-nav-Minecraft").wait_until_visible(0)
            return
        except AXError as error:
            if error.reason != "missing":
                raise
    if surface != "pane":
        show_sidebar(ax)
    if surface == "editor":
        ax.get_by_id("sidebar-overview").click()
        ax.get_by_id("editor-nav-Minecraft").wait_until_visible()


def pending_action(ui, ax, surface, restart, cancel, *, restarting):
    with held_fixture_backend(ui):
        (restart if restarting else cancel).click()
        if surface == "pane":
            action = "Restarting" if restarting else "Canceling"
            ax.get_by_id("launch-status", name=f"{action} WoolSource…").wait_until_visible(5)
        restart.expect_disabled()
        cancel.expect_disabled()
        print(f"Verified disabled {surface} controls while the backend request was pending.", flush=True)


def check_surface(ui, app, surface, *, replacement_failure=False):
    script = '''
if [ "$(wc -l < qa-attempts)" -gt 1 ]; then
    if kill -0 "$(head -1 qa-attempts)" 2>/dev/null; then
        touch qa-overlap
        exit 71
    fi
fi
# A blocking FIFO read holds the shell without spawning a child to clean up.
IFS= read -r release < qa-gate
exit 72
'''
    setup = '''
        mkfifo .minecraft/qa-gate
        mkdir patches
        cat > patches/net.minecraft.json <<'JSON'
{"formatVersion":1,"uid":"net.minecraft","name":"Minecraft","version":"1.20.1","compatibleJavaMajors":[17]}
JSON
    '''
    with command_fixture(ui, app, script, extra_setup=setup) as (base, ax):
        restart_id, cancel_id = {
            "pane": ("restart-launch", "cancel-launch"),
            "sidebar": ("sidebar-restart", "sidebar-stop"),
            "editor": ("editor-restart", "editor-stop"),
        }[surface]
        restart = ax.get_by_id(restart_id, name="Restart Launch")
        cancel = ax.get_by_id(cancel_id, name="Cancel Launch")
        restart.expect_absent()
        ax.get_by_id("sidebar-launch", name="Launch").click()
        wait_for_marker(ui, base,
                        'test -s .minecraft/qa-attempts && kill -0 "$(head -1 .minecraft/qa-attempts)" 2>/dev/null',
                        "The first pre-launch command did not reach its hold point.")
        status = ax.get_by_id("launch-status", name="Starting WoolSource…")
        status.wait_until_visible()
        if "AXGroup" not in status.inspect():
            raise AssertionError("The launch status is missing its accessible role.")
        focus_surface(ax, surface)
        for button in (restart, cancel):
            button.wait_until_actionable()
            if not {"AXButton", "AXPress", "id"}.issubset(button.inspect()):
                raise AssertionError(f"The {surface} launch controls need identified button actions.")
        if replacement_failure:
            restart.click()
        else:
            pending_action(ui, ax, surface, restart, cancel, restarting=True)
        wait_for_marker(ui, base,
                        'test "$(wc -l < .minecraft/qa-attempts)" -ge 2',
                        "Restart Launch did not start a fresh pre-launch command.")
        guest_check(ui, base + '''
            test "$(wc -l < .minecraft/qa-attempts)" -eq 2
            test ! -e .minecraft/qa-overlap
            test "$(head -1 .minecraft/qa-attempts)" != "$(tail -1 .minecraft/qa-attempts)"
            if kill -0 "$(head -1 .minecraft/qa-attempts)" 2>/dev/null; then exit 1; fi
            kill -0 "$(tail -1 .minecraft/qa-attempts)" 2>/dev/null
        ''', "Restart did not release the original command before starting exactly one replacement.")
        if replacement_failure:
            release_command(ui, base)
        else:
            focus_surface(ax, surface)
            pending_action(ui, ax, surface, restart, cancel, restarting=False)
        if surface == "editor":
            try:
                ax.get_by_role("AXButton", name="Launch").wait_until_visible(20)
            except AXError as error:
                if error.reason != "missing":
                    raise
                ax.get_by_id("sidebar-launch", name="Launch").wait_until_actionable(60)
        else:
            ax.get_by_id("sidebar-launch", name="Launch").wait_until_actionable(60)
        ax.get_by_id(restart_id).expect_absent()
        ax.get_by_id(cancel_id).expect_absent()
        if replacement_failure:
            expect_console_diagnostic(ax, "Pre-Launch command failed with code 72.")
        else:
            expect_quiet_abort(ax)
        guest_check(ui, base + '''
            if kill -0 "$(tail -1 .minecraft/qa-attempts)" 2>/dev/null; then exit 1; fi
        ''', "The replacement command stayed alive after the launcher returned to idle.")
        ui.stop(app, menu=False)
        guest_check(ui, base + '''
            test "$(wc -l < .minecraft/qa-attempts)" -eq 2
            test ! -e .minecraft/qa-overlap
        ''', "Returning to idle unexpectedly queued another attempt.")
        result = "reported its failure" if replacement_failure else "cancelled it"
        print(f"The {surface} controls replaced the first command once and {result}.", flush=True)


def exercise(ui, app):
    for surface in ("pane", "sidebar", "editor"):
        check_surface(ui, app, surface)
    check_surface(ui, app, "pane", replacement_failure=True)
