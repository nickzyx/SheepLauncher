# SPDX-License-Identifier: GPL-3.0-only
"""Observe window fitting and guard cases using a real signed-in Minecraft client."""

import time

from ..accounts.instance_profile import select_instance
from ..instance_management import shortcut_game as game
from ..launching.stop import preserve_workspace
from ..workspace import tab_count
from .window_size import guest_check, launcher_bounds


def fixture_paths(root):
    return root + r'''
        cfg=WoolSource/instance.cfg
        log=WoolSource/.minecraft/logs/latest.log
        test -f "WoolSource/$tag" && test -f "$cfg" && test ! -L "$cfg"
    '''


def set_dimensions(ui, base, width, height):
    guest_check(ui, base + f"""
        printf '%s\\n' 'OverrideWindow=true' 'OverrideMiscellaneous=true' \\
            'MinecraftWinWidth={width}' 'MinecraftWinHeight={height}' 'LaunchMaximized=false' \\
            'CloseAfterLaunch=false' 'QuitAfterGameStop=false' \\
            'OverrideConsole=true' 'ShowConsole=false' 'ShowConsoleOnError=false' >> "$cfg"
    """, "Could not prepare the synthetic game configuration")


def screen_bounds(ui, base, *, fullscreen=False):
    mode = "screen" if fullscreen else "visible"
    result = guest_check(ui, base + '"$HOME/SheepQA/runtime/window-bounds" ' + mode,
                         "Could not measure the fixed guest display")
    if len(result.split()) != 2 or not all(v.isdigit() and int(v) > 0 for v in result.split()):
        raise AssertionError("Expected a positive synthetic display width and height.")
    return result


def wait_bounds(ui, base, expected):
    deadline = time.monotonic() + 6
    while time.monotonic() < deadline:
        actual = launcher_bounds(ui, base)
        if actual == expected:
            return True
        time.sleep(.4)
    print("Synthetic host dimensions expected", expected, "measured", actual, flush=True)
    return False


def wait_display_fit(ui, base, expected):
    # Finder/Dock can change the usable space as a new client appears.
    # Never accept an approximate or oversized result.
    current = screen_bounds(ui, base)
    observed = launcher_bounds(ui, base)
    print("Synthetic host dimensions before launch", expected, "available during play", current,
          "measured", observed, flush=True)
    return wait_bounds(ui, base, current)


def wait_game(ui, base):
    game.wait_for(ui, base, r"""grep -q 'Setting user: ' "$log" &&
        /usr/sbin/lsof -a -c java -t "$log" 2>/dev/null | grep -q .""",
        "The signed-in Minecraft client did not reach startup.", 600, starting=True)
    ui.wait("Singleplayer", timeout=180)
    ui.wait("Quit Game")
    game.check_player(ui, base, False)


def launch(ui, ax, base):
    guest_check(ui, base + 'test ! -e "$log" && test ! -L "$log"', "The fixture game log was not fresh")
    game.mark_launch(ui, base)
    ax.get_by_id("sidebar-launch").click()
    wait_game(ui, base)


def quit_game(ui, base):
    ui.click("Quit Game")
    game.wait_for(ui, base, r"""grep -q 'Stopping!' "$log" &&
        ! /usr/sbin/lsof -t "$log" >/dev/null 2>&1""", "Minecraft did not exit cleanly.", 60)


def exercise(ui, app, mode):
    if mode not in {"fullscreen", "clamp", "multiple_tabs"}:
        raise ValueError("Unknown window-layout scenario")
    with preserve_workspace(ui, app) as root:
        base = fixture_paths(root)
        dimensions = (1600, 1000) if mode == "clamp" else (700, 440)
        set_dimensions(ui, base, *dimensions)
        ax = select_instance(ui, app)
        if mode == "fullscreen":
            previous = launcher_bounds(ui, base)
            green = guest_check(ui, base + '"$HOME/SheepQA/runtime/window-bounds" fullscreen-control',
                                "Could not locate the native fullscreen control")
            # Find the green circle within the native titlebar. Never retain the frame.
            from io import BytesIO
            from PIL import Image
            cx, cy = map(int, green.split())
            ui.words()
            frame = Image.open(BytesIO(ui.frame)).convert("RGB")
            pixels = []
            for x in range(cx - 9, cx + 18):
                for y in range(cy - 6, cy + 19):
                    r, g, b = frame.getpixel((x, y))
                    if g > 135 and g > r + 50 and g > b + 40:
                        pixels.append((x, y))
            if len(pixels) < 12:
                raise RuntimeError("Could not identify a green native fullscreen control.")
            position = tuple(round(sum(axis) / len(pixels)) for axis in zip(*pixels))
            ui.screen.mouseMove(*position)
            time.sleep(.12)
            ui.screen.mousePress(1)
            ui.screen.mouseMove(400, 400)
            expected = screen_bounds(ui, base, fullscreen=True)
            if previous == expected:
                raise AssertionError("The fixture must begin outside fullscreen.")
            deadline = time.monotonic() + 15
            while time.monotonic() < deadline and launcher_bounds(ui, base) != expected:
                time.sleep(0.3)
            if launcher_bounds(ui, base) != expected:
                print("Synthetic host dimensions expected", expected, "measured", launcher_bounds(ui, base), flush=True)
                raise RuntimeError("Could not enter native fullscreen in the guest.")
        elif mode == "multiple_tabs":
            ax.get_by_id("new-tab", name="New Tab").click()
            tab_count(ui, 2)
            ax.get_by_id("instance/WoolSource").click()
            ax.get_by_id("instance-sidebar", name="Selected instance: WoolSource").wait_until_visible()
            expected = launcher_bounds(ui, base)
        else:
            expected = screen_bounds(ui, base)
            if launcher_bounds(ui, base) == expected:
                raise AssertionError("The clamp fixture could not observe a resize.")

        launch(ui, ax, base)
        try:
            compare = wait_display_fit if mode == "clamp" else wait_bounds
            if not compare(ui, base, expected):
                raise AssertionError("The live game's host window did not retain the expected geometry.")
            print(f"Live pane geometry verified during {mode.replace('_', ' ')}.", flush=True)
        finally:
            quit_game(ui, base)
        ui.stop(app, menu=False)
