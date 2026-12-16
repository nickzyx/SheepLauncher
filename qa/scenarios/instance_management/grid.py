# SPDX-License-Identifier: GPL-3.0-only
"""Check the installed instance grid using only disposable guest data."""

from contextlib import contextmanager
from io import BytesIO
import time

from ..launching.stop import preserve_workspace
from . import shortcut_game


def grid_icon(ui):
    from pathlib import Path
    from PIL import Image, ImageChops, ImageDraw, ImageStat

    center, baseline = ui.wait("Azalea", leftmost=True)
    image = Image.open(BytesIO(ui.frame)).convert("RGB")
    asset = Path(__file__).resolve().parents[3] / "launcher/minecraft-workspace/resources/grass.png"
    with Image.open(asset) as source:
        original = source.convert("RGB")
    gray = image.convert("L").load()

    # Check all four edges and the turf line before comparing the entire image.
    probes = ((0, 40), (79, 40), (40, 0), (40, 79),
              (18, 24), (18, 32), (60, 24), (60, 32))
    candidates = []
    # A full-width tile starts at 116 points minus padding and group borders.
    for size in range(97, min(226, baseline - 2, image.width + 1)):
        template = original.resize((size, size), Image.Resampling.LANCZOS)
        pixels = template.convert("L").load()
        samples = [(a, b, pixels[a, b]) for a, b in
                   ((int(u * size / 80), int(v * size / 80)) for u, v in probes)]
        for y in range(max(0, baseline - size - 29), min(image.height - size, baseline - size - 3) + 1):
            for x in range(max(0, center - 80), min(image.width - size, center - 4) + 1):
                error = sum(abs(gray[x + dx, y + dy] - tone) for dx, dy, tone in samples)
                error += sum(abs(gray[a, b] - gray[x, y]) for a, b in
                             ((x + size - 1, y), (x, y + size - 1), (x + size - 1, y + size - 1)))
                candidates.append((error, x, y, size))
    matches = []
    for _, x, y, size in sorted(candidates)[:32]:
        template = original.resize((size, size), Image.Resampling.LANCZOS)
        alpha = Image.new("L", (size, size))
        ImageDraw.Draw(alpha).rounded_rectangle((0, 0, size - 1, size - 1), radius=8, fill=255)
        region = image.crop((x, y, x + size, y + size))
        surface = Image.new("RGB", region.size, region.getpixel((0, 0)))
        target = Image.composite(template, surface, alpha)
        score = max(ImageStat.Stat(ImageChops.difference(target, region)).mean)
        matches.append((score, x, y, size, ImageChops.difference(region, surface)))
    if not matches:
        raise AssertionError("No room for a grass block above the grid title")
    score, x, y, size, ink = min(matches, key=lambda match: match[0])
    if score > 9:
        raise AssertionError(f"The grid icon did not match the grass artwork (pixel error {score:.1f})")

    # Corners expose the pane surface while the middle spans the entire square.
    mid = size // 2
    ink = ink.convert("L").point(lambda value: 255 if value > 24 else 0)
    if any(ink.getpixel((a, b)) for a in (1, size - 2) for b in (1, size - 2)):
        raise AssertionError("Expected rounded grid icon corners")
    horizontal = ink.crop((0, mid - 1, size, mid + 2)).getbbox()
    vertical = ink.crop((mid - 1, 0, mid + 2, size)).getbbox()
    if not horizontal or not vertical:
        raise AssertionError("The grid icon has no visible grass block")
    width, height = horizontal[2] - horizontal[0], vertical[3] - vertical[1]
    if any(abs(edge - size) > 1.5 for edge in (width, height)):
        raise AssertionError(f"Unexpected grass dimensions {width} by {height} in a {size}-point icon")
    return image, x, y, size


def verify_selection(ui, app, root):
    from PIL import Image, ImageChops

    label = "Azalea Valley Orchard With Snowy Mountain Peaks"
    ui.shell(root + f"""test -f "WoolSource/$tag" && sed -i '' 's/^name=WoolSource$/name={label}/' WoolSource/instance.cfg""")
    ui.launch(app)
    ax = ui.ax(app)
    ax.get_by_id("instance/Seed").click(45)
    item = ax.get_by_id("instance/WoolSource", name=label).wait_until_actionable()
    if not {"id", "AXButton", "AXPress"}.issubset(item.inspect()):
        raise AssertionError("Missing accessible grid item")
    ui.screen.mouseMove(78, 14)
    image, x, y, size = grid_icon(ui)
    ax.get_by_id("library-total-playtime").expect_absent()
    for title, _, _ in ui.labels + ui.enlarged_words():
        if any(s in title.casefold() for s in ("installed instances", "prism backend", "sheep backend", "total play time")):
            raise AssertionError("Library still shows the removed summary")
    bg = image.getpixel((x + size + 5, y + size // 2))

    def contrast(a, b):
        return max(abs(c - d) for c, d in zip(image.getpixel((a, b)), bg))

    if any(contrast(a, y + size // 2) > 8 for a in range(x + size + 2, x + size + 5)):
        raise AssertionError("Grid has a card border or background beside the icon")
    rows = [b for b in range(y + size + 4, y + size + 46)
            if any(contrast(a, b) > 45 for a in range(x, x + size))]
    if not rows or max(rows) - min(rows) < 18:
        raise AssertionError("Long instance title did not wrap below its icon")
    left = min(a for b in rows[:8] for a in range(x, x + size) if contrast(a, b) > 45)
    if left > x + 4:
        raise AssertionError("Instance title is not left aligned with its icon")
    if any(contrast(a, b) > 45 for b in rows for a in range(x + size + 1, x + size + 10)):
        raise AssertionError("Instance title extends past the right edge of its icon")
    # The same hover surface should extend from the icon padding to the title.
    points = [(x - 6, y + size // 2), (x + size + 5, y + size // 2),
              (x + size // 2, y - 6), (x - 6, y + size + 12)]
    for pointer_y in (y + size // 2, y + size + 12, None):
        if pointer_y is None:
            ui.screen.mouseMove(78, 14)
        else:
            ui.screen.mouseMove(x + size // 2, pointer_y)
        time.sleep(0.25)
        ui.words()
        frame = Image.open(BytesIO(ui.frame)).convert("RGB")
        for point in points:
            delta = max(abs(c - d) for c, d in zip(image.getpixel(point), frame.getpixel(point)))
            if (delta > 2) != (pointer_y is not None):
                raise AssertionError("Instance hover did not cover the tile or clear on mouse exit")
    item.click()
    ax.get_by_id("instance-sidebar", name="Selected instance: " + label).wait_until_visible()
    ui.wait("Azalea", leftmost=True)
    selected = Image.open(BytesIO(ui.frame)).convert("RGB")
    # Color and focus underlines may change, but existing glyphs must stay put.
    for line in range(2):
        top = y + size + 4 + line * 20
        ink = [(a, b) for b in range(top, top + 20) for a in range(x, x + size)
               if contrast(a, b) > 80]
        remaining = sum(max(abs(c - d) for c, d in zip(selected.getpixel(point), bg)) > 24
                        for point in ink)
        if not ink or remaining < 0.95 * len(ink):
            raise AssertionError("Selecting the instance moved or rewrapped its title")
    # Compare the straight parts of the two-pixel perimeter where an outline would appear.
    edges = (
        (x + 16, y, x + size - 16, y + 2),
        (x + 16, y + size - 2, x + size - 16, y + size),
        (x, y + 16, x + 2, y + size - 16),
        (x + size - 2, y + 16, x + size, y + size - 16),
    )
    for edge in edges:
        diff = ImageChops.difference(image.crop(edge), selected.crop(edge))
        if any(high > 8 for _, high in diff.getextrema()):
            raise AssertionError("Selecting the instance changed its icon outline")
    # Pressing and releasing must leave the hovered background and icon unchanged.
    ui.screen.mouseMove(x + size // 2, y + size // 2)
    time.sleep(0.25)
    ui.words()
    region = (x + 12, y + 12, x + size - 12, y + size - 12)
    hovered = Image.open(BytesIO(ui.frame)).convert("RGB")
    ui.screen.mouseDown(1)
    try:
        time.sleep(0.1)
        ui.words()
        pressed = Image.open(BytesIO(ui.frame)).convert("RGB")
        for point in points:
            if max(abs(c - d) for c, d in zip(hovered.getpixel(point), pressed.getpixel(point))) > 2:
                raise AssertionError("Pressing the instance changed its hover background")
        diff = ImageChops.difference(hovered.crop(region), pressed.crop(region))
        if any(high > 8 for _, high in diff.getextrema()):
            raise AssertionError("Pressing the instance changed its icon appearance")
    finally:
        ui.screen.mouseUp(1)
    time.sleep(0.1)
    ui.words()
    released = Image.open(BytesIO(ui.frame)).convert("RGB")
    ui.screen.mouseMove(78, 14)
    for point in points:
        if max(abs(c - d) for c, d in zip(hovered.getpixel(point), released.getpixel(point))) > 2:
            raise AssertionError("Releasing the instance did not restore the hover background")
    ax.get_by_id("split_pane_right", name="Split Right").click()
    ax.get_by_id("pane/0/instance/WoolSource", name=label).wait_until_visible()
    ax.get_by_id("pane/1/instance/WoolSource", name=label).click()
    ax.get_by_id("instance-sidebar", name="Selected instance: " + label).wait_until_visible()
    ui.wait("Azalea", leftmost=True)
    print("Verified scaled grid art, stable two-line title alignment, no summary or outline, and split selection.", flush=True)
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
