# SPDX-License-Identifier: GPL-3.0-only
"""Check maximized launch, persistence, and Prism's version-dependent warning."""

from ..accounts.instance_profile import select_instance
from ..launching.stop import preserve_workspace
from .window_layout_guards import fixture_paths, launch, quit_game, screen_bounds, set_dimensions, wait_display_fit
from .window_size import guest_check, launcher_bounds, open_settings, save


WARNING = "This Minecraft version approximates maximized mode using the available screen size."


def maximized(ax):
    control = ax.get_by_id("instance-window-maximized", name="Start Minecraft maximized")
    control.wait_until_actionable()
    if not {"AXCheckBox", "id", "AXPress"}.issubset(control.inspect()):
        raise AssertionError("Expected an identified, actionable maximized switch.")
    return control


def exercise(ui, app):
    with preserve_workspace(ui, app) as root:
        base = fixture_paths(root)
        set_dimensions(ui, base, 700, 440)
        ax = select_instance(ui, app)
        override, width, height = open_settings(ax)
        override.expect_checked()
        control = maximized(ax)
        warning = ax.get_by_id("instance-window-maximized-warning")
        warning.expect_absent()
        control.click()
        control.expect_checked()
        ax.get_by_id("instance-window-maximized-warning", name=WARNING).wait_until_visible()
        if warning.inspect() != ["AXGroup", "id"]:
            raise AssertionError("Expected a read-only maximized compatibility warning.")
        control.click()
        warning.expect_absent()
        ax.get_by_id("save-settings").expect_disabled()
        control.click()
        save(ax)
        control.expect_checked()
        width.run("value", value="700")
        height.run("value", value="440")
        ui.stop(app, menu=False)

        guest_check(ui, base + r'''
            grep -iqx LaunchMaximized=true "$cfg"
            grep -qx MinecraftWinWidth=700 "$cfg"
            grep -qx MinecraftWinHeight=440 "$cfg"
        ''', "Maximization did not persist alongside the explicit dimensions")
        ax = select_instance(ui, app)
        open_settings(ax)
        maximized(ax).expect_checked()
        ax.get_by_id("instance-window-maximized-warning", name=WARNING).wait_until_visible()
        ui.stop(app, menu=False)

        ax = select_instance(ui, app)
        expected = screen_bounds(ui, base)
        if launcher_bounds(ui, base) == expected:
            raise AssertionError("The maximized fixture could not observe a resize.")
        launch(ui, ax, base)
        try:
            if not wait_display_fit(ui, base, expected):
                raise AssertionError("The live maximized launch did not use the visible screen bounds.")
            guest_check(ui, base + r'''
                pid=$(/usr/sbin/lsof -a -c java -t "$log" 2>/dev/null | sort -u)
                [[ "$pid" =~ ^[0-9]+$ ]]
                "$HOME/SheepQA/runtime/window-bounds" "$pid" |
                    awk 'NF==2 && $1>700 && $2>440 {found=1} END {exit !found}'
            ''', "The maximized launch did not enlarge both dimensions of the live game pane")
            print("Maximized launch took precedence over the saved dimensions on a signed-in client.", flush=True)
        finally:
            quit_game(ui, base)
        ui.stop(app, menu=False)

        guest_check(ui, base + r'''
            test ! -e WoolSource/patches && test ! -L WoolSource/patches
            mkdir WoolSource/patches
            printf '%s\n' '{"formatVersion":1,"uid":"net.minecraft","name":"Synthetic legacy trait","version":"1.20.1","+traits":["legacyLaunch"]}' \
                > WoolSource/patches/net.minecraft.json
        ''', "Could not set the tagged fixture's synthetic Prism legacy trait")
        ax = select_instance(ui, app)
        open_settings(ax)
        maximized(ax).expect_checked()
        ax.get_by_id("instance-window-maximized-warning").expect_absent()
        ui.stop(app, menu=False)
        print("Prism's synthetic legacy trait suppresses the compatibility warning.", flush=True)



def combined(ui, app):
    # Both checks run in a single modern client and a synthetic legacy editor.
    if not hasattr(ui, "maximized_result"):
        try:
            exercise(ui, app)
        except (RuntimeError, AssertionError, TimeoutError) as error:
            ui.maximized_result = error
            raise
        ui.maximized_result = True
    elif ui.maximized_result is not True:
        raise ui.maximized_result
