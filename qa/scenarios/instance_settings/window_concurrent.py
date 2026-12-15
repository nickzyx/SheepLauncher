# SPDX-License-Identifier: GPL-3.0-only
"""Keep a running game intact when another tagged client requests a window size."""

import time
import uuid

from ..accounts.instance_profile import select_instance
from ..instance_management import shortcut_game as game
from ..launching.stop import preserve_workspace
from .window_layout_guards import fixture_paths, launch, quit_game, set_dimensions, wait_game
from .window_size import guest_check, launcher_bounds


def exercise(ui, app):
    with preserve_workspace(ui, app) as root:
        follower_id = "WoolFollow" + uuid.uuid4().hex[:10]
        base = fixture_paths(root) + f"follower={follower_id}\n"
        follower = base + '''
            log=$follower/.minecraft/logs/latest.log
            test -f "$follower/$tag" && test ! -L "$follower"
        '''
        set_dimensions(ui, base, 800, 500)
        guest_check(ui, base + r'''
            test ! -e "$follower" && test ! -L "$follower"
            mkdir "$follower"
            touch "$follower/$tag"
            cp WoolSource/mmc-pack.json $follower/mmc-pack.json
            mkdir $follower/.minecraft
            cp WoolSource/.minecraft/options.txt $follower/.minecraft/options.txt
            sed -e "s/^name=.*/name=$follower/" \
                -e 's/^MinecraftWinWidth=.*/MinecraftWinWidth=700/' \
                -e 's/^MinecraftWinHeight=.*/MinecraftWinHeight=440/' "$cfg" > $follower/instance.cfg
        ''', "Could not prepare a second independently tagged game")
        ax = select_instance(ui, app)
        try:
            launch(ui, ax, base)
            expected = launcher_bounds(ui, base)
            guest_check(ui, base + r'''
                /usr/sbin/lsof -a -c java -t "$log" | sort -u > "WoolSource/owner-$tag"
                grep -qE '^[0-9]+$' "WoolSource/owner-$tag"
                test "$(wc -l < "WoolSource/owner-$tag")" -eq 1
            ''', "Could not identify the first tagged Java process")
            ax.get_by_id("new-tab", name="New Tab").click()
            ax.get_by_id("instance/" + follower_id).click()
            ax.get_by_id("instance-sidebar", name="Selected instance: " + follower_id).wait_until_visible()
            guest_check(ui, follower + 'test ! -e "$log" && test ! -L "$log"', "The second game log was not fresh")
            game.mark_launch(ui, follower)
            ax.get_by_id("sidebar-launch").click()
            wait_game(ui, follower)
            try:
                if launcher_bounds(ui, base) != expected:
                    raise AssertionError("The second live game changed the shared window geometry.")
                guest_check(ui, base + r'''
                    test "$(cat "WoolSource/owner-$tag")" = "$(/usr/sbin/lsof -a -c java -t "$log" | sort -u)"
                ''', "The first game's process changed during the second launch")
                print("Concurrent tagged games retained the first game's process and workspace geometry.", flush=True)
            finally:
                quit_game(ui, follower)

            print("Hide QA second game quit", flush=True)
            # Closing the second game normally selects the first game automatically.
            # Only reactivate the synthetic tab when its menu is still hidden.
            try:
                ui.wait("Quit Game", timeout=8)
            except TimeoutError:
                from ax import AXError
                try:
                    ax.get_by_role("AXRadioButton", name="WoolSource").click(2)
                except AXError as error:
                    if error.reason not in ("unsupported", "missing"):
                        raise
                    ui.click("WoolSource", exact=True)
                ui.wait("Quit Game", timeout=60)
            print("Hide QA first game visible", flush=True)
            # The first click may just activate the background client. Retry only
            # while this tagged owner is still alive and its menu remains visible.
            ui.click("Quit Game")
            time.sleep(2)
            active = guest_check(ui, base + r'''
                if ! grep -q 'Stopping!' "$log" &&
                    test "$(cat "WoolSource/owner-$tag")" = "$(/usr/sbin/lsof -a -c java -t "$log" | sort -u)"; then echo active; fi
            ''', "Could not check the synthetic first client")
            if active == "active":
                print("Hide QA refocusing original game", flush=True)
                ui.click("WoolSource", exact=True)
                ui.wait("Quit Game", timeout=15)
                quit_game(ui, base)
            else:
                game.wait_for(ui, base, r"""grep -q 'Stopping!' "$log" &&
                    ! /usr/sbin/lsof -t "$log" >/dev/null 2>&1""", "First Minecraft did not exit cleanly.", 60)
        finally:
            if ui.process and ui.process.poll() is None:
                ui.stop(app, menu=False)
            deadline = time.monotonic() + 30
            while time.monotonic() < deadline:
                status = guest_check(ui, follower + r'''
                    if /usr/sbin/lsof -t +D WoolSource >/dev/null 2>&1 ||
                        /usr/sbin/lsof -t +D "$follower" >/dev/null 2>&1; then
                        echo open
                    else
                        echo closed
                    fi
                ''', "Could not check fixture game lifetimes")
                if status == "closed":
                    break
                time.sleep(0.5)
            else:
                raise RuntimeError("A tagged game was still using the fixture after cleanup.")
