# SPDX-License-Identifier: GPL-3.0-only
"""Temporary Minecraft identity and launch-time account recovery in signed-in Tart."""
import subprocess
import uuid
from pathlib import Path

from . import expect_console_diagnostic
from ..accounts.instance_profile import select_instance
from ..instance_management import shortcut_game as game
from ..instance_management.copy import fixture
from .stop import preserve_workspace


def button(scope, identifier, label=None):
    control = scope.get_by_id(identifier, name=label).wait_until_actionable(20)
    if not {"AXButton", "id", "AXPress"}.issubset(control.inspect()):
        raise AssertionError("Missing button semantics for " + identifier)
    return control


def dialog(ax, identifier, label):
    card = ax.get_by_id(identifier, name=label).wait_until_visible(30)
    if card.inspect()[:2] != ["AXWindow", "id"]:
        raise AssertionError("Missing dialog semantics for " + identifier)
    return ax.within(identifier)


def offline_dialog(ax):
    button(ax, "sidebar-launch-offline", "Launch Offline").click()
    scope = dialog(ax, "launch-offline-dialog", "Launch Offline")
    field = scope.get_by_id("launch-offline-name", name="Offline player name").wait_until_visible()
    if not {"AXTextField", "id"}.issubset(field.inspect()):
        raise AssertionError("Missing offline player field semantics")
    button(scope, "launch-offline-submit", "Launch Offline")
    return scope, field


def check_saved(ui, base, name):
    ui.shell(base + f'name={name}\n' + r'''
        set -- ../accounts.json WoolSource/instance.cfg
        if test -e "$settings"; then set -- "$@" "$settings"; fi
        for file in "$@"; do
            test ! -L "$file" && test -s "$file" || exit 61
            if grep -Fq "$name" "$file"; then exit 62; else test "$?" = 1; fi
        done
    ''')


def validation(ui, app):
    name = "qa" + uuid.uuid4().hex[:14]
    with preserve_workspace(ui, app) as base:
        ax = select_instance(ui, app)
        scope, field = offline_dialog(ax)
        submit = scope.get_by_id("launch-offline-submit")
        field.fill(name[:2])
        submit.expect_disabled()
        ui.key("enter")
        field.wait_until_visible()
        field.fill(name[:3])
        submit.wait_until_actionable()
        field.fill(name[:3] + " ")
        submit.expect_disabled()
        field.fill(name)
        submit.wait_until_actionable()
        field.fill(name + "x")
        submit.expect_disabled()
        ui.key("esc")
        field.expect_absent()
        scope, field = offline_dialog(ax)
        field.fill(name)
        button(scope, "launch-offline-cancel", "Cancel").click()
        field.expect_absent()
        ax.get_by_id("sidebar-launch").wait_until_actionable()
        ui.stop(app, menu=False)
        ui.shell(base + 'test ! -e WoolSource/.minecraft/logs/latest.log')
        check_saved(ui, base, name)


def missing_metadata(ui, app):
    name = "qa" + uuid.uuid4().hex[:12]
    with preserve_workspace(ui, app) as base:
        ui.shell(base + r"""
            test ! -e ../meta/net.minecraft/qa-uninstalled.json
            printf 'OverrideConsole=true\nShowConsole=false\nShowConsoleOnError=false\n' >> WoolSource/instance.cfg
            printf '%s\n' '{"formatVersion":1,"components":[{"uid":"net.minecraft","version":"qa-uninstalled","important":true}]}' > WoolSource/mmc-pack.json
        """)
        ax = select_instance(ui, app)
        scope, field = offline_dialog(ax)
        field.fill(name)
        button(scope, "launch-offline-submit", "Launch Offline").click()
        field.expect_absent()
        reason = ("Instance update failed because: Minecraft component metadata is missing or invalid. "
                  "Launch online first, then try offline again.")
        ax.get_by_id("sidebar-launch-offline").wait_until_actionable(60)
        expect_console_diagnostic(ax, reason)
        ui.stop(app, menu=False)
        ui.shell(base + r"""
            test ! -e ../meta/net.minecraft/qa-uninstalled.json
            test ! -e WoolSource/.minecraft/logs/latest.log
        """)
        check_saved(ui, base, name)
        print("Missing offline metadata rejected without starting Minecraft", flush=True)


def offline(ui, app):
    missing_metadata(ui, app)
    name = "qa" + uuid.uuid4().hex[:12]
    with preserve_workspace(ui, app) as base:
        base += 'log=WoolSource/.minecraft/logs/latest.log\n'
        # Offline launch checks installed dependencies without resolving new
        # ones. Mirror the component list of a prepared vanilla installation.
        ui.shell(base + r'''
            test ! -e "$log" && test ! -L "$log"
            test -s ../meta/net.minecraft/1.20.1.json && test -s ../meta/org.lwjgl3/3.3.1.json || exit 67
            cat > WoolSource/mmc-pack.json <<'JSON'
{"formatVersion":1,"components":[
    {"uid":"org.lwjgl3","version":"3.3.1","dependencyOnly":true},
    {"uid":"net.minecraft","version":"1.20.1","important":true}
]}
JSON
            printf 'OverrideConsole=true\nShowConsole=false\nShowConsoleOnError=false\n' >> WoolSource/instance.cfg
        ''')
        ax = select_instance(ui, app)
        scope, field = offline_dialog(ax)
        field.fill(name)
        game.mark_launch(ui, base)
        button(scope, "launch-offline-submit", "Launch Offline").click()
        field.expect_absent()
        ax.get_by_id("cancel-launch", name="Cancel Launch").wait_until_actionable(30)
        ax.get_by_id("restart-launch", name="Restart Launch").expect_disabled()
        game.wait_for(ui, base, r'''grep -q 'Setting user: ' "$log" &&
            /usr/sbin/lsof -a -c java -t "$log" 2>/dev/null | grep -q .''',
                      "No fresh offline Minecraft client startup", 360, starting=True)
        ui.wait("Singleplayer", timeout=180)
        ui.wait("Quit Game")
        # Check the real client identity inside Tart. Singleplayer is
        # replaced by Play Demo World on the demo title screen.
        if ui.shell(base + f'''if grep -q 'Setting user: {name}$' "$log"; then echo matched; fi''') != "matched":
            raise AssertionError("Minecraft did not use the temporary player name")
        print("Live non-demo Minecraft client reported the temporary player", flush=True)
        ui.shell(base + r'''
            set -C
            /usr/sbin/lsof -a -c java -t "$log" > "WoolSource/owner-$tag"
            test "$(wc -l < "WoolSource/owner-$tag")" -eq 1
        ''')
        button(ax, "toggle-instance-sidebar", "Show Instance Sidebar").click()
        stop = button(ax, "sidebar-stop", "Stop Game")
        ax.get_by_id("sidebar-launch-offline").expect_absent()
        ax.get_by_id("sidebar-restart").expect_absent()
        print("Offline launch and restart hidden in active game sidebar", flush=True)
        stop.click()
        ax.get_by_id("stop-game-dialog").wait_until_visible()
        ax.within("stop-game-dialog").get_by_id("stop-game-confirm").click()
        game.wait_for(ui, base, r'''! /usr/sbin/lsof -a -c java -t "$log" >/dev/null 2>&1 &&
            ! kill -0 "$(head -1 "WoolSource/owner-$tag")" 2>/dev/null''', "Offline client failed to stop", 60)
        ax.get_by_id("instance/WoolSource").wait_until_visible(30)
        ax.get_by_id("sidebar-stop").expect_absent()
        ui.stop(app, menu=False)
        check_saved(ui, base, name)
        print("Temporary offline identity verified in the running client and absent from settings", flush=True)


def recovery(ui, app, action):
    if action == "signIn":
        recovery(ui, app, "empty")
    if action not in ("empty", "signIn", "reauthenticate"):
        raise ValueError("Unknown account recovery action")
    with fixture(ui, app, "shortcut_game") as base:
        relay = Path(__file__).with_name("recovery.pl").read_text()
        start = base + r'''
            umask 077
            set -C
            export SHEEP_BACKEND="$PWD/WoolSource/relay-$tag"
            export QA_TAG="$tag"
            printf 'OverrideConsole=true\nShowConsole=false\nShowConsoleOnError=false\n' >> WoolSource/instance.cfg
            cat > "$SHEEP_BACKEND" <<'PERL'
''' + relay + 'PERL\n' + f'export QA_RECOVERY={action}\n' + r'''
            chmod 700 "$SHEEP_BACKEND"
            exec /bin/bash "$HOME/SheepQA/runtime/guest.sh" sheep
        '''
        ui.app = app
        ui.process = subprocess.Popen([*ui.remote, start], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        ax = ui.ax(app)
        ax.get_by_id("instance/WoolSource").click(45)
        for accept in (False, True):
            button(ax, "sidebar-launch", "Launch").click()
            title, label = ("Sign in again", "Reauthenticate") if action == "reauthenticate" else ("Microsoft sign-in required", "Sign In")
            reason = ("No signed-in account is available to play Minecraft: Java Edition."
                      if action == "empty" else "Synthetic launch account failure")
            scope = dialog(ax, "launch-recovery-dialog", f"{title}: {reason}")
            submit = button(scope, "launch-recovery-submit", label)
            if accept:
                submit.click()
                if action == "reauthenticate":
                    button(ax, "retry-sign-in", "Try Again").click()
                    button(ax, "new-code", "Get Fresh Code").click()
                    ax.get_by_id("retry-sign-in").expect_absent()
                button(ax, "cancel-login", "Cancel").click()
                ax.get_by_id("cancel-login").expect_absent()
                ui.shell(base + r"""
                    for i in {1..50}; do
                        if test -d "WoolSource/cancelled-$tag"; then exit 0; fi
                        sleep .1
                    done
                    exit 66
                """)
            else:
                button(scope, "launch-recovery-cancel", "Cancel").click()
                ax.get_by_id("launch-recovery-dialog").expect_absent()
        ui.stop(app, menu=False)
        ui.shell(base + 'test ! -e WoolSource/.minecraft/logs/latest.log')
