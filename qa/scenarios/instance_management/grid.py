# SPDX-License-Identifier: GPL-3.0-only
"""Check the installed instance grid using only disposable guest data."""

from contextlib import contextmanager
from io import BytesIO
import time

from ..launching.stop import preserve_workspace
from . import shortcut_game


def grid_icon(ui):
    from PIL import Image
    # The grass block occupies 56 × 61 of its 64-unit transparent canvas. Find turf and
    # brown soil independently of the current workspace color scheme.
    center, baseline = ui.wait("Azalea", leftmost=True)
    image = Image.open(BytesIO(ui.frame)).convert("RGB")
    points = []
    for y in range(baseline - 104, baseline - 9):
        for x in range(center - 65, center + 70):
            r, g, b = image.getpixel((x, y))
            if (g > r + 18 and g > b + 36) or (r > g + 16 and g > b + 9):
                points.append((x, y))
    if len(points) < 4000:
        raise AssertionError("No full-size grass block above the grid title")
    xs, ys = zip(*points)
    x, y = min(xs), min(ys)
    width, height = max(xs) - x + 1, max(ys) - y + 1
    if not (69 <= width <= 71 and 75 <= height <= 78):
        raise AssertionError(f"Expected an 80-point grid icon, got {width} by {height}")
    return image, x - 5, y - 2


def verify_selection(ui, app, root):
    label = "Azalea Valley Orchard With Snowy Mountain Peaks"
    ui.shell(root + f"""test -f "WoolSource/$tag" && sed -i '' 's/^name=WoolSource$/name={label}/' WoolSource/instance.cfg""")
    ui.launch(app)
    ax = ui.ax(app)
    ax.get_by_id("instance/Seed").click(45)
    item = ax.get_by_id("instance/WoolSource", name=label).wait_until_actionable()
    if not {"id", "AXButton", "AXPress"}.issubset(item.inspect()):
        raise AssertionError("Missing accessible grid item")
    image, x, y = grid_icon(ui)
    ax.get_by_id("library-total-playtime").expect_absent()
    for title, _, _ in ui.labels + ui.enlarged_words():
        if any(s in title.casefold() for s in ("installed instances", "prism backend", "sheep backend", "total play time")):
            raise AssertionError("Library still shows the removed summary")
    bg = image.getpixel((x + 114, y + 40))

    def contrast(a, b):
        return max(abs(c - d) for c, d in zip(image.getpixel((a, b)), bg))

    if any(contrast(a, y + 40) > 8 for a in range(x + 82, x + 114)):
        raise AssertionError("Grid has a card border or background beside the icon")
    rows = [b for b in range(y + 84, y + 126)
            if any(contrast(a, b) > 45 for a in range(x, x + 105))]
    if not rows or max(rows) - min(rows) < 18:
        raise AssertionError("Long instance title did not wrap below its icon")
    left = min(a for b in rows[:8] for a in range(x, x + 105) if contrast(a, b) > 45)
    if left > x + 4:
        raise AssertionError("Instance title is not left aligned with its icon")
    item.click()
    ax.get_by_id("instance-sidebar", name="Selected instance: " + label).wait_until_visible()
    ax.get_by_id("split_pane_right", name="Split Right").click()
    ax.get_by_id("pane/0/instance/WoolSource", name=label).wait_until_visible()
    ax.get_by_id("pane/1/instance/WoolSource", name=label).click()
    ax.get_by_id("instance-sidebar", name="Selected instance: " + label).wait_until_visible()
    ui.wait("Azalea", leftmost=True)
    print("Verified 80-point grid art, two-line left alignment, no summary and split selection.", flush=True)
    ui.stop(app, menu=False)


@contextmanager
def activation(ui, app, edit):
    with preserve_workspace(ui, app) as root:
        base = root + r'''
            cfg="${settings%/*}/library/launcher.cfg"
            guard="../.activation-$tag"
            log=WoolSource/.minecraft/logs/latest.log
            test -f "$cfg" && test ! -L "$cfg"
        '''
        ui.shell(base + r'''
            test ! -e "$log" && test ! -L "$log"
            if grep -Fqx "name=Amber Reef" ./*/instance.cfg; then exit 76; fi
            test -f "WoolSource/$tag" && test ! -L WoolSource
            mkdir -m 700 "$guard"
            cp -p "$cfg" "$guard/original"
            cmp -s "$cfg" "$guard/original"
        ''')
        try:
            ui.shell(base + 'value=' + ('true' if edit else 'false') + r'''
                sed -i '' '/^EditInstanceOnDoubleClick=/d' "$cfg"
                printf '\nEditInstanceOnDoubleClick=%s\n' "$value" >> "$cfg"
                grep -Fxq "EditInstanceOnDoubleClick=$value" "$cfg"
                printf 'OverrideConsole=true\nShowConsole=false\n' >> WoolSource/instance.cfg
            ''')
            ui.shell(base + """sed -i '' 's/^name=WoolSource$/name=Amber Reef/' WoolSource/instance.cfg""")
            ui.launch(app)
            ax = ui.ax(app)
            ax.get_by_id("instance/Seed").click(45)
            ax.get_by_id("instance/WoolSource", name="Amber Reef").wait_until_actionable()
            x, y = ui.wait("Amber Reef", exact=True, leftmost=True)
            ui.screen.mouseMove(x, y - 50)
            time.sleep(.25)
            ui.screen.mousePress(1)
            ax.get_by_id("instance-sidebar", name="Selected instance: Amber Reef").wait_until_visible()
            ui.shell(base + 'test "$(plutil -extract selected_instance raw "$settings")" = WoolSource')
            if not edit:
                shortcut_game.mark_launch(ui, base)
            time.sleep(.8)
            ui.screen.mousePress(1)
            time.sleep(.08)
            ui.screen.mousePress(1)
            yield ax, base
        finally:
            try:
                if ui.process and ui.process.poll() is None:
                    ui.stop(app, menu=False)
            finally:
                ui.shell(base + r'''
                    test -f "$guard/original" && test ! -L "$guard/original"
                    cp -p "$guard/original" "$cfg"
                    cmp -s "$guard/original" "$cfg"
                    rm -- "$guard/original"
                    rmdir "$guard"
                ''')
                print("Restored the exact original workspace preferences.", flush=True)


def edit_on_activate(ui, app):
    """Double-click the icon to edit without starting the game."""
    with activation(ui, app, True) as (ax, base):
        ax.get_by_id("editor-nav-Minecraft").wait_until_visible()
        ax.get_by_id("editor-nav-Version").wait_until_actionable()
        ui.wait("Amber Reef")
        ui.stop(app, menu=False)
        ui.shell(base + 'test ! -e "$log" && test -f "WoolSource/$tag"')


def activate_card(ui, app):
    """Launch the tagged game by double-click and verify the player and clean exit."""
    with activation(ui, app, False) as (ax, base):
        shortcut_game.wait_for(ui, base, r'''grep -q 'Setting user: ' "$log" &&
            /usr/sbin/lsof -a -c java -t "$log" >/dev/null 2>&1''', "No signed-in client", 600, starting=True)
        ui.wait("Singleplayer", timeout=180)
        ui.wait("Quit Game")
        try:
            shortcut_game.check_player(ui, base, False)
        finally:
            ui.click("Quit Game")
            shortcut_game.wait_for(ui, base, r'''grep -q 'Stopping!' "$log" &&
                ! /usr/sbin/lsof -t "$log" >/dev/null 2>&1''', "Client did not stop", 60)
        ax.get_by_id("instance/WoolSource").click(30)
        ax.get_by_id("sidebar-launch").wait_until_actionable()
