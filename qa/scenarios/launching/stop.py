# SPDX-License-Identifier: GPL-3.0-only
"""Cancel and confirm a force stop at the disposable game's title screen."""
import time
from contextlib import contextmanager
from . import expect_quiet_abort
from .restart import show_sidebar
from ..instance_management.copy import fixture
from ..instance_management import shortcut_game as game


@contextmanager
def preserve_workspace(ui, app, *, playable=True):
    with fixture(ui, app, "shortcut_game" if playable else "shortcut") as root:
        root += r'''
            settings="$HOME/Library/Application Support/Minecraft Workspace/Sheep/workspace/launcher-settings.json"
            safe="WoolSource/settings-$tag"
            test ! -L "$settings" && test -f "WoolSource/$tag" || exit 70
        '''
        ui.shell(root + 'if test -f "$settings"; then cp -p "$settings" "$safe"; fi')
        try:
            yield root
        finally:
            if ui.process and ui.process.poll() is None:
                ui.stop(app, menu=False)
            ui.shell(root + '''
                if test -f "$safe"; then cp -p "$safe" "$settings"; cmp -s "$safe" "$settings"
                else rm -f -- "$settings"; fi
            ''')


def restart_running(ui, app):
    exercise(ui, app, restart=True)


def exercise(ui, app, *, restart=False):
    with preserve_workspace(ui, app) as root:
        base = root + r'''
            test -f "WoolSource/$tag"
            log=WoolSource/.minecraft/logs/latest.log
            owner="WoolSource/owner-$tag"
        '''
        ui.shell(base + r'''
            printf 'OverrideConsole=true\nShowConsole=false\nShowConsoleOnError=false\n' >> WoolSource/instance.cfg
        ''')
        ui.launch(app)
        print("Sheep opening tagged launch fixture", flush=True)
        ax = ui.ax(app)
        ax.get_by_id("instance/WoolSource").click(45)
        ax.get_by_id("instance-sidebar", name="Selected instance: WoolSource").wait_until_visible()
        game.mark_launch(ui, base)
        ax.get_by_id("sidebar-launch").click()
        print("Sheep client launch submitted", flush=True)
        game.wait_for(ui, base, r'''grep -q 'Setting user: ' "$log" && /usr/sbin/lsof -a -c java -t "$log" 2>/dev/null | grep -q .''',
                      "No signed-in game startup", 600, starting=True)
        ui.wait("Singleplayer", timeout=180)
        ui.wait("Quit Game")
        ui.shell(base + r'''
            set -C
            /usr/sbin/lsof -a -c java -t "$log" > "$owner"
            test "$(wc -l < "$owner")" -eq 1
        ''')
        try:
            print("Sheep title screen and one Java owner confirmed", flush=True)
            stop = ax.get_by_id("sidebar-stop", name="Stop Game")
            ax.get_by_id("toggle-instance-sidebar", name="Show Instance Sidebar").click(15)
            print("Sheep game sidebar opened", flush=True)
            time.sleep(2)
            stop.wait_until_actionable(20)
            print("Sheep stop button actionable", flush=True)
            if restart:
                again = ax.get_by_id("sidebar-restart", name="Restart Game")
                confirm = ax.within("restart-game-dialog")
                again.click()
                confirm.get_by_id("restart-game-cancel").click()
                ax.get_by_id("restart-game-dialog").expect_absent()
                ui.shell(base + r'''test "$(cat "$owner")" = "$(/usr/sbin/lsof -a -c java -t "$log")"''')
                again.click()
                confirm.get_by_id("restart-game-confirm").click()
                game.wait_for(ui, base, r'''! kill -0 "$(cat "$owner")" 2>/dev/null &&
                    grep -q 'Setting user: ' "$log" &&
                    /usr/sbin/lsof -a -c java -t "$log" 2>/dev/null | grep -q .''',
                              "Replacement client did not take over after restart", 600, starting=True)
                ui.wait("Singleplayer", timeout=180)
                ui.wait("Quit Game")
                ui.shell(base + r'''
                    replacement="$(/usr/sbin/lsof -a -c java -t "$log")"
                    test -n "$replacement" && test "$replacement" != "$(cat "$owner")" || exit 1
                    test "$(echo "$replacement" | wc -l)" -eq 1 || exit 1
                    echo "$replacement" > "$owner"
                ''')
                print("Restart cancellation retained the owner and confirmation replaced it once", flush=True)
                show_sidebar(ax)
                stop.wait_until_actionable(20)
            dialog = ax.within("stop-game-dialog")
            def request_stop():
                try:
                    stop.click(20)
                except RuntimeError as exc:
                    if "helper failed or timed out" not in str(exc):
                        raise
                    print("Sheep AX press response lost; checking dialog without repeating press", flush=True)
                ax.get_by_id("stop-game-dialog", name="Force Stop Minecraft? WoolSource. Unsaved progress and world data may be lost.").wait_until_visible()
            request_stop()
            print("Sheep stop dialog requested", flush=True)
            dialog.get_by_id("stop-game-cancel").click()
            ax.get_by_id("stop-game-dialog").expect_absent()
            stop.wait_until_actionable()
            ui.shell(base + r'''test "$(cat "$owner")" = "$(/usr/sbin/lsof -a -c java -t "$log")"''')
            print("Cancellation retained the same running client", flush=True)
            request_stop()
            dialog.get_by_id("stop-game-confirm").click()
            game.wait_for(ui, base, r'''! /usr/sbin/lsof -a -c java -t "$log" >/dev/null 2>&1 &&
                ! kill -0 "$(head -1 "$owner")" 2>/dev/null''',
                          "The confirmed client was still running", 60)
            ax.get_by_id("instance/WoolSource").wait_until_visible(30)
            ax.get_by_id("stop-game-dialog").expect_absent()
            ax.get_by_id("sidebar-stop").expect_absent()
            expect_quiet_abort(ax)
            print("Sheep confirmed stop released Java process and control", flush=True)
        except Exception:
            if ui.shell(base + r'''if /usr/sbin/lsof -a -c java -t "$log" >/dev/null 2>&1; then echo alive; fi''') == "alive":
                ui.key("esc")
                ui.click("Quit Game", timeout=15)
            raise
        ui.stop(app, menu=False)
