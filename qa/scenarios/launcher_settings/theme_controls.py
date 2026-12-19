# SPDX-License-Identifier: GPL-3.0-only
"""Verify the editor, conflict handling and real pack rendering in the guest."""
from contextlib import contextmanager
from io import BytesIO
import time
from . import open_settings, sort_label
from .appearance_packs import field, gallery, packs, guest


def press(ax, ident, label):
    print("Checking theme action", ident, flush=True)
    control = ax.get_by_id(ident, name=label).wait_until_actionable()
    if not {"AXButton", "id", "AXPress"}.issubset(control.inspect()):
        raise AssertionError("Missing named theme button semantics: " + ident)
    control.click()


def rendered(ui, rgb):
    from PIL import Image

    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        ui.words()
        image = Image.open(BytesIO(ui.frame)).convert("RGB")
        colors = image.getcolors(maxcolors=image.width * image.height)
        if sum(count for count, color in colors if all(abs(a-b)<6 for a,b in zip(color,rgb))) > 300:
            return
        time.sleep(.3)
    raise AssertionError("Synthetic color absent from rendered pack preview")


def cancel_native_import(ax):
    ax.get_by_role("AXButton", name="Select a Theme ZIP").wait_until_visible(20)
    ax.get_by_role("AXButton", name="Cancel").click()


def exercise(ui, app):
    with packs(ui, app) as base:
        ax, card = gallery(ui, app, False)
        press(ax, "new-dark-theme", "New dark theme")
        ax.get_by_id("theme-name").wait_until_visible()
        press(ax, "cancel-theme", "Cancel")
        card.click()
        card.expect_selected()
        time.sleep(.6)
        ax.get_by_id("launcher-settings-search").fill("Import Theme")
        ui.click("Appearance", leftmost=True, exact=True)
        ax.get_by_id("edit-theme").wait_until_actionable()
        rendered(ui, (16, 32, 48))
        print("Verified real custom palette and canceled new-theme editor", flush=True)
        press(ax, "theme-more", "More")
        time.sleep(.5)
        ui.key("esc")
        press(ax, "import-theme", "Import Theme…")
        cancel_native_import(ax)
        press(ax, "edit-theme", "Edit Theme…")
        name = ax.get_by_id("theme-name", name="Theme name").wait_until_visible()
        name.run("value", value="Wool Night")
        name.fill("Wool Local")
        guest(ui, base + r"""
            test -f "themes/WoolPack/$tag"
            sed -i '' 's/Wool Night/Wool External/' themes/WoolPack/theme.json
        """)
        press(ax, "save-theme", "Save")
        ax.get_by_id("theme-editor-error", name="The theme changed on disk. Reopen the editor to edit the latest version.").wait_until_visible()
        press(ax, "cancel-theme", "Cancel")
        ax.get_by_id("edit-theme").wait_until_actionable()
        field(ax, "launcher-settings-search", "Search launcher settings").fill("Light Mode")
        ui.click("Appearance", leftmost=True, exact=True)
        light = ax.get_by_id("light-theme-options", name="Light Mode").wait_until_visible()
        if light.inspect()[:2] != ["AXList", "id"]:
            raise AssertionError("Missing light theme list semantics")
        merino = ax.within("light-theme-options").get_by_id("theme-card/bright", name="Merino Light")
        if not {"AXStaticText", "id", "AXPress"}.issubset(merino.wait_until_actionable().inspect()):
            raise AssertionError("Missing light theme option semantics")
        press(ax, "new-light-theme", "New light theme")
        field(ax, "theme-name", "Theme name").wait_until_visible()
        press(ax, "cancel-theme", "Cancel")
        light.wait_until_visible()
        print("Verified light list, built-in option and New light theme cancellation", flush=True)
        ui.stop(app, menu=False)
        guest(ui, base + r"""
            test "$(plutil -extract name raw themes/WoolPack/theme.json)" = 'Wool External'
            grep -qx DarkTheme=WoolPack "$localcfg"
        """)
        print("Conflict protected external edits and import cancellation preserved selection", flush=True)
        ax, card = gallery(ui, app, True)
        card.click()
        card.expect_selected()
        rendered(ui, (0, 255, 85))
        header = ax.within("launcher-settings-page")
        press(header, "icon-theme-more", "More")
        ui.click("Import Theme…", exact=True)
        cancel_native_import(ax)
        card.expect_selected()
        ax.get_by_id("import-icon-theme").expect_absent()
        ui.stop(app, menu=False)
        guest(ui, base + 'grep -qx IconTheme=WoolPack "$localcfg" || exit 72')
        print("Custom SVG preview verified in memory and canceled import preserved the active icon theme", flush=True)


def settings_page(ax, label):
    button = ax.get_by_id("preferences-navigation/" + label, name=label)
    if not {"AXButton", "id", "AXPress"}.issubset(button.wait_until_actionable().inspect()):
        raise AssertionError("Settings navigation lacks button semantics")
    button.click()
    ax.get_by_id("launcher-settings-page", name=label).wait_until_visible()


def library_pane_colors(frame, x, y, name, expected):
    """Compare the 34px header and body in one frame relative to the window controls."""
    from PIL import ImageStat

    # Sample a blank part of the header and the padding just above the grid.
    header = ImageStat.Stat(frame.crop((x+110, y+37, x+170, y+47))).median
    body = ImageStat.Stat(frame.crop((x+110, y+62, x+170, y+66))).median
    if header != body or max(abs(a-b) for a, b in zip(body, expected)) > 1:
        raise AssertionError(f"{name} library header {header}, body {body}, expected {expected}")
    print(name, "library header and body RGB", header, body, flush=True)


def merino_launcher(ui, ax):
    from PIL import Image, ImageStat
    from ..workspace import library_tab_center, window_controls

    ax.get_by_id("workspace-tab/0", name="Sheep Launcher").expect_checked()
    x, y = library_tab_center(ui)
    frame = Image.open(BytesIO(ui.frame)).convert("RGB")
    tab = ImageStat.Stat(frame.crop((x-35, y+9, x+35, y+12))).median
    if max(abs(a-b) for a, b in zip(tab, (45, 48, 52))) > 1:
        raise AssertionError(f"Merino Dark active tab RGB {tab} differs from #2d3034")
    # Locate the two straight horizontal runs around the 32px tab. The
    # title center can move a few pixels with OCR and font metrics.
    for side in (-1, 1):
        rows = [ImageStat.Stat(frame.crop((x-24, row, x+24, row+1))).median
                for row in (y + side * offset for offset in range(11, 22))]
        if not any(max(abs(a-b) for a, b in zip(rgb, (58, 61, 65))) <= 1 for rgb in rows):
            raise AssertionError("Merino Dark active tab is missing its #3a3d41 outline")
    title_x, title_y = window_controls(ui)
    frame = Image.open(BytesIO(ui.frame)).convert("RGB")
    library_pane_colors(frame, title_x, title_y, "Merino Dark", (13, 17, 23))
    # The straight left edge separates the outside gutter and the pane.
    expected = [(9, 13, 19), (42, 46, 51), (13, 17, 23)]
    for edge in range(max(1, title_x-60), title_x-30):
        strip = [ImageStat.Stat(frame.crop((col, title_y+68, col+1, title_y+148))).median
                 for col in (edge-1, edge, edge+1)]
        if all(max(abs(a-b) for a, b in zip(actual, rgb)) <= 1
               for actual, rgb in zip(strip, expected)):
            print("Merino Dark tab with #3a3d41 outline, launcher canvas, 1px outline and pane RGB", tab, strip, flush=True)
            return
    raise AssertionError("Merino Dark library pane lacks the expected canvas, 1px edge or fill")


def merino_settings(ui, ax):
    """Check the sidebar edges and adjacent Settings surfaces in one live frame."""
    from PIL import Image, ImageStat

    ax.get_by_id("launcher-settings-page", name="General").wait_until_visible()
    field(ax, "launcher-settings-search", "Search launcher settings")
    card_x, card_y = sort_label(ui, ax)
    x, y = ui.wait("General", exact=True, leftmost=True)
    frame = Image.open(BytesIO(ui.frame)).convert("RGB")

    samples = {}

    def sample(label, box, expected):
        actual = ImageStat.Stat(frame.crop(box)).median
        samples[label] = bytes(actual).hex()
        if max(abs(a-b) for a, b in zip(actual, expected)) > 1:
            raise AssertionError(f"Merino Dark {label} RGB {actual} differs from {expected}")

    # Locate the vertical outline relative to the General row, away from
    # curved corners. Both one-pixel edges must separate sidebar and canvas.
    canvas, sidebar, outline = (9, 13, 19), (13, 17, 23), (36, 45, 59)
    def edge_matches(column):
        return sum(max(abs(a-b) for a, b in zip(frame.getpixel((column, row)), outline)) <= 1
                   for row in range(y, y + 100)) >= 95

    lefts = [left for left in range(x-105, x-35) if edge_matches(left) and edge_matches(left+207)]
    if len(lefts) != 1:
        raise AssertionError("Expected two matching 1px Merino Dark outline edges on the 208px sidebar")
    left = lefts[0]
    for edge, inward in ((left, 1), (left+207, -1)):
        sample("outline", (edge, y, edge+1, y+100), outline)
        for delta, label, rgb in ((-1, "canvas", canvas), (1, "sidebar", sidebar)):
            column = edge + inward * delta
            sample(label, (column, y, column+1, y+100), rgb)
    sample("active navigation", (left+130, y-5, left+165, y+5), (23, 28, 34))
    sample("search", (left+140, y-42, left+170, y-34), (30, 35, 41))
    sample("card", (card_x-36, card_y-9, card_x+36, card_y+9), (16, 20, 26))
    print("Merino Dark Settings with 1px sidebar edges", samples, flush=True)


def toggle_appearance(ui, ax, base, key, label):
    from ax import AXError

    switch = ax.get_by_id(key, name=label).wait_until_actionable()
    if not {"AXCheckBox", "id", "AXPress"}.issubset(switch.inspect()):
        raise AssertionError("Expected identified appearance switch: " + key)
    switch.expect_checked()
    switch.click()
    deadline = time.monotonic() + 5
    while True:
        try:
            switch.run("checked", 0)
        except AXError as error:
            if error.reason != "unchecked":
                raise
            break
        if time.monotonic() >= deadline:
            raise AssertionError(f"{key} remained checked after turning it off")
        time.sleep(.1)
    time.sleep(.8)
    guest(ui, base + f'grep -qx {key}=false "$localcfg" || exit 76')
    switch.click()
    switch.expect_checked()
    time.sleep(.8)
    guest(ui, base + f'grep -qx {key}=true "$localcfg" || exit 77')
    print(key, "disabled and restored through AX and persisted", flush=True)


def rex_presets(ui, app):
    """Check saved theme IDs, gallery selection and restored tab and pane colors."""
    from PIL import Image, ImageStat
    from ..workspace import library_tab_center, window_controls

    def gallery_mode(mode):
        label = mode.title() + " Mode"
        field(ax, "launcher-settings-search", "Search launcher settings").fill(label)
        settings_page(ax, "Appearance")
        scope = mode + "-theme-options"
        ax.get_by_id(scope, name=label).wait_until_visible()
        return ax.within(scope)

    with packs(ui, app) as base:
        guest(ui, base + r"""
            sed -i '' '/^InterfaceStyle=/d; /^LightTheme=/d; /^TintWithTheme=/d' "$localcfg"
            printf '\nInterfaceStyle=classic\nTintWithTheme=true\nLightTheme=bright\n' >> "$localcfg"
        """)
        ui.launch(app)
        ax = ui.ax(app)
        ax.get_by_id("instance/Seed").wait_until_visible(45)
        time.sleep(.8)
        merino_launcher(ui, ax)
        open_settings(ui, ax)
        settings_page(ax, "General")
        merino_settings(ui, ax)
        settings_page(ax, "Appearance")
        toggle_appearance(ui, ax, base, "TintWithTheme", "Theme tint")
        for key, options in (
            ("ColorScheme", (("auto", "Auto"), ("light", "Light"), ("dark", "Dark"))),
            ("InterfaceStyle", (("glass", "Glass"), ("classic", "Default"))),
        ):
            group = "preferences-appearance/" + key
            for value, label in options:
                option = ax.get_by_id(f"{group}/{value}", name=label)
                option.click()
                option.expect_checked()
                time.sleep(.8)
                guest(ui, base + f'grep -qx "{key}={value}" "$localcfg" || exit 78')
        for mode in ("light", "dark"):
            gallery_mode(mode)
            ax.get_by_id(mode.title() + "ExtendedPalette").expect_absent()
        for mode, preset, name, expected, pane in (
            ("dark", "builtin/abyssal-trench", "Abyssal Trench", (30, 48, 66), None),
            ("dark", "builtin/heliotrope", "Heliotrope Haze", (54, 48, 70), None),
            ("light", "builtin/buttercream", "Buttercream Diner", (253, 248, 233), (252, 243, 218)),
            ("light", "builtin/catppuccin-latte", "Catppuccin Latte", (239, 241, 245), (239, 241, 245)),
            ("dark", "builtin/catppuccin-frappe", "Catppuccin Frappé", (48, 52, 70), (48, 52, 70)),
            ("dark", "builtin/catppuccin-macchiato", "Catppuccin Macchiato", (36, 39, 58), (36, 39, 58)),
            ("dark", "builtin/catppuccin-mocha", "Catppuccin Mocha", (30, 30, 46), (30, 30, 46)),
            ("dark", "builtin/tokyo-night", "Tokyo Night", (22, 22, 30), (26, 27, 38)),
            ("dark", "builtin/tokyo-night-storm", "Tokyo Night Storm", (31, 35, 53), (36, 40, 59)),
            ("light", "builtin/tokyo-night-light", "Tokyo Night Light", (218, 220, 227), (230, 231, 237)),
            ("dark", "builtin/rose-pine", "Rosé Pine", (38, 35, 58), (25, 23, 36)),
            ("dark", "builtin/rose-pine-moon", "Rosé Pine Moon", (57, 53, 82), (35, 33, 54)),
            ("light", "builtin/rose-pine-dawn", "Rosé Pine Dawn", (242, 233, 225), (250, 244, 237)),
            ("dark", "builtin/gruvbox-dark", "Gruvbox Dark", (60, 56, 54), (40, 40, 40)),
            ("light", "builtin/gruvbox-light", "Gruvbox Light", (235, 219, 178), (251, 241, 199)),
            ("dark", "builtin/solarized-dark", "Solarized Dark", (0, 43, 54), (0, 43, 54)),
            ("light", "builtin/solarized-light", "Solarized Light", (253, 246, 227), (253, 246, 227)),
            ("dark", "builtin/nord-polar-night", "Nord Polar Night", (67, 76, 94), (59, 66, 82)),
            ("light", "builtin/nord-snow-storm", "Nord Snow Storm", (236, 239, 244), (236, 239, 244)),
            ("dark", "builtin/nord-frost", "Nord Frost", (67, 76, 94), (46, 52, 64)),
            ("dark", "builtin/nord-aurora", "Nord Aurora", (76, 86, 106), (46, 52, 64)),
        ):
            card = gallery_mode(mode).get_by_id("theme-card/" + preset, name=name)
            if not {"AXStaticText", "id", "AXPress"}.issubset(card.wait_until_actionable().inspect()):
                raise AssertionError("Theme preset lacks named option semantics")
            card.click()
            card.expect_selected()
            time.sleep(1)
            ui.stop(app, menu=False)
            guest(ui, base + f"""
                grep -qx 'ColorScheme={mode}' "$localcfg" || exit 73
                grep -qx '{mode.title()}Theme={preset}' "$localcfg" || exit 74
                grep -qx 'Theme={preset}' "$localcfg" || exit 75
            """)
            ui.launch(app)
            ax.get_by_id("instance/Seed").wait_until_visible(45)
            tab = ax.get_by_id("workspace-tab/0", name="Sheep Launcher")
            if not {"AXRadioButton", "id", "AXPress"}.issubset(tab.wait_until_actionable().inspect()):
                raise AssertionError("Library tab lacks accessible tab semantics")
            # AccessKit maps selected tabs to AXRadioButton with AXValue=true.
            tab.expect_checked()
            tab.click()
            tab.expect_checked()
            time.sleep(.8)
            # AX does not expose paint. Sample inside the sole active tab,
            # just below its title, away from the glyph and rounded corners.
            x, y = library_tab_center(ui)
            frame = Image.open(BytesIO(ui.frame)).convert("RGB")
            actual = ImageStat.Stat(frame.crop((x-35, y+9, x+35, y+12))).median
            if max(abs(a-b) for a, b in zip(actual, expected)) > 4:
                raise AssertionError(f"{name} active tab RGB {actual} differs from {expected}")
            if pane is not None:
                title_x, title_y = window_controls(ui)
                frame = Image.open(BytesIO(ui.frame)).convert("RGB")
                library_pane_colors(frame, title_x, title_y, name, pane)
            open_settings(ui, ax)
            settings_page(ax, "Appearance")
            gallery_mode(mode)
            card.expect_selected()
            print(name, "restored selected with active tab RGB", actual, flush=True)
        ui.stop(app, menu=False)


def compact_editor(ui, app):
    """Edit the tagged synthetic pack and verify the sparse v2 document on disk."""
    with packs(ui, app) as base:
        guest(ui, base + r"""
            test -f "themes/WoolPack/$tag"
            printf '%s\n' '{"format":"sheep-theme-v2","name":"Wool Night","mode":"dark","palette":{"background":"#101820","surface":"#182028","text":"#F0F4FF","accent":"#BADEFF"}}' > themes/WoolPack/theme.json
        """)
        ax, card = gallery(ui, app, False)
        card.click()
        card.expect_selected()
        field(ax, "launcher-settings-search", "Search launcher settings").fill("Import Theme")
        ui.click("Appearance", leftmost=True, exact=True)
        ax.get_by_id("edit-theme").click()
        ax.get_by_id("theme-basic").expect_checked()
        field(ax, "background", "Background").fill("invalid")
        ax.get_by_id("theme-color-error-background").wait_until_visible()
        ax.get_by_id("save-theme").click()
        ax.get_by_id("theme-editor-error").wait_until_visible()
        guest(ui, base + r"""
            test "$(plutil -extract palette.background raw themes/WoolPack/theme.json)" = '#101820'
        """)
        field(ax, "background", "Background").fill("#120D27")
        ax.get_by_id("theme-pick-palette-accent").click()
        ax.get_by_id("theme-swatch-palette-accent-0").click()
        ax.get_by_id("accent").run("value", value="#FFFFFF")
        ax.get_by_id("theme-mode-light").click()
        ax.get_by_id("theme-mode-light").expect_checked()
        ax.get_by_id("theme-mode-dark").click()
        ax.get_by_id("theme-mode-dark").expect_checked()
        ax.get_by_id("theme-advanced").click()
        ax.get_by_id("theme-advanced").expect_checked()
        ax.get_by_id("theme-advanced-semantic").click()
        ax.get_by_id("background.canvas").fill("#233344")
        ax.get_by_id("theme-reset-semantic-background.canvas").click()
        ax.get_by_id("background.canvas").run("value", value="")
        ax.get_by_id("theme-components").click()
        ax.get_by_id("theme-components").expect_checked()
        ax.get_by_id("theme-component-tabs").click()
        tab = ax.get_by_id("tabs.activeBackground")
        tab.fill("#1B2842")
        ax.get_by_id("theme-reset-overrides-tabs.activeBackground").click()
        tab.run("value", value="")
        tab.fill("#314159")
        ax.get_by_id("save-theme").click()
        ax.get_by_id("edit-theme").wait_until_actionable()
        guest(ui, base + r"""
            file=themes/WoolPack/theme.json
            test "$(plutil -extract format raw "$file")" = sheep-theme-v2
            test "$(plutil -extract mode raw "$file")" = dark
            grep -Eq '"background" *: *"#120[Dd]27"' "$file"
            grep -Eq '"tabs[.]activeBackground" *: *"#314159"' "$file"
            if grep -Eq '"(presetDefaults|background[.]canvas)"' "$file"; then exit 78; fi
        """)
        ax.get_by_id("edit-theme").click()
        ax.get_by_id("theme-components").click()
        ax.get_by_id("theme-component-tabs").click()
        ax.get_by_id("tabs.activeBackground").run("value", value="#314159")
        ax.get_by_id("cancel-theme").click()
        ax.get_by_id("edit-theme").wait_until_actionable()
        ui.stop(app, menu=False)


@contextmanager
def glass_backdrop(ui):
    import subprocess
    from PIL import Image

    reduced = ui.shell("""osascript -l JavaScript -e 'ObjC.import("AppKit");
        $.NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceTransparency'""")
    if reduced not in ("true", "false"):
        raise RuntimeError("Could not read guest Reduce Transparency status")
    print("Guest Reduce Transparency", reduced, flush=True)
    command = 'cd "$HOME/SheepQA/runtime" && touch glass-running && exec ./glass-backdrop'
    process = subprocess.Popen([*ui.remote, command], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        time.sleep(1)
        if process.poll() is not None:
            raise RuntimeError("Could not start the synthetic backdrop")
        ui.words()
        image = Image.open(BytesIO(ui.frame)).convert("RGB")
        colors = image.getcolors(image.width * image.height)
        orange = sum(n for n, (r, g, b) in colors if r > 210 and g > 80 and b < 70)
        blue = sum(n for n, (r, g, b) in colors if b > 210 and g > 60 and r < 85)
        if min(orange, blue) < image.width * image.height // 5:
            raise AssertionError("Synthetic blue and orange stripes not visible behind Sheep")
        yield
    finally:
        ui.shell('rm -f "$HOME/SheepQA/runtime/glass-running"')
        process.wait(timeout=10)


def glass_controls(ui, app):
    """Exercise Glass on disposable preferences, including restored slider values."""
    from PIL import Image, ImageChops

    controls = (
        ("Transparency", 0, 100),
        ("Blur", 0, 200),
        ("Saturation", 0, 200),
        ("Brightness", -50, 50),
    )

    def frame():
        ui.words()
        return Image.open(BytesIO(ui.frame)).convert("RGB")

    def appearance():
        ui.launch(app)
        ax.get_by_id("instance/Seed").wait_until_visible(45)
        open_settings(ui, ax)
        settings_page(ax, "Appearance")

    def endpoint(code):
        # VNC Home and End do not reliably produce macOS function keys.
        ui.shell(f"""osascript -l JavaScript -e 'ObjC.import("CoreGraphics");
            for (const down of [true,false])
                $.CGEventPost(0,$.CGEventCreateKeyboardEvent(null,{code},down))' >/dev/null""")
        time.sleep(.25)

    def saved(key, value):
        print("Checking persisted", key, value, flush=True)
        time.sleep(1)
        guest(ui, base + f'grep -qx "{key}={value}" "$localcfg" || exit 78')

    def library(*, locate_tab=False):
        from ..workspace import library_tab_center, window_controls

        ui.stop(app, menu=False)
        ui.launch(app)
        ax.get_by_id("instance/Seed").wait_until_actionable(45).click()
        ax.get_by_id("instance-sidebar").wait_until_visible()
        time.sleep(1)
        # Drain queued VNC frames from the previous process before sampling.
        ui.words()
        ui.words()
        center = library_tab_center(ui) if locate_tab else None
        left, top = window_controls(ui)
        width, height = map(int, ui.shell('"$HOME/SheepQA/runtime/window-bounds" sheep').split())
        left -= 54
        top -= 15
        return frame(), (left, top, width, height), center

    def check_focus(active, center, bounds):
        x, y = center
        front = """osascript -l JavaScript -e 'ObjC.import("AppKit");
            ObjC.unwrap($.NSWorkspace.sharedWorkspace.frontmostApplication.executableURL.lastPathComponent)'"""
        if ui.shell(front) != "SheepLauncher":
            raise AssertionError("Sheep was not active before focus check")
        ui.shell("""osascript -l JavaScript -e 'ObjC.import("AppKit");
            $.NSRunningApplication.runningApplicationsWithBundleIdentifier("com.apple.finder")
            .firstObject.activateWithOptions(2)' >/dev/null""")
        time.sleep(1)
        if ui.shell(front) != "Finder":
            raise AssertionError("Finder did not take focus")
        ui.words()
        inactive = frame()
        left, top, _, _ = bounds
        tab_box = (x-35, y-7, x+35, y+9)
        strip_box = (x+165, y+9, x+245, y+12)
        header_box = (left+18, top+44, left+145, top+67)
        if sum(active.crop(header_box).convert("L").histogram()[120:]) < 50:
            raise AssertionError("Pane header sample lacks visible foreground")
        tab_delta = ImageChops.difference(active.crop(tab_box), inactive.crop(tab_box))
        if max(high for _, high in tab_delta.getextrema()) <= 3:
            raise AssertionError("Tab bar did not dim after deactivation")
        for label, box in (("Tab bar background", strip_box), ("Pane header", header_box)):
            delta = ImageChops.difference(active.crop(box), inactive.crop(box))
            if max(high for _, high in delta.getextrema()) > 3:
                raise AssertionError(f"{label} changed after deactivation")
        print("Tabs dimmed while the bar background and pane header stayed steady", flush=True)
        ui.screen.mouseMove(x, y)
        ui.screen.mousePress(1)
        time.sleep(.6)
        if ui.shell(front) != "SheepLauncher":
            raise AssertionError("Sheep did not regain focus")

    with glass_backdrop(ui), packs(ui, app) as base:
        guest(ui, base + r"""
            sed -Ei '' '/^(InterfaceStyle|GlassFullWorkspace|GlassTransparency|GlassBlur|GlassSaturation|GlassBrightness)=/d' "$localcfg"
            printf '\nInterfaceStyle=classic\n' >> "$localcfg"
        """)
        ax = ui.ax(app)
        appearance()
        glass = ax.get_by_id("preferences-appearance/InterfaceStyle/glass", name="Glass")
        for label, _, _ in controls:
            ax.get_by_id("Glass" + label).expect_absent()
        ax.get_by_id("GlassFullWorkspace").expect_absent()
        glass.click()
        glass.expect_checked()
        saved("InterfaceStyle", "glass")
        from ax import AXError
        switch = ax.get_by_id("GlassFullWorkspace", name="Apply to panes and sidebar")
        switch.wait_until_actionable()
        try:
            switch.run("checked", 0)
        except AXError as error:
            if error.reason != "unchecked":
                raise
        else:
            raise AssertionError("Glass scope must default to off")
        transparency = ax.get_by_id("GlassTransparency", name="Transparency")
        transparency.run("fill", value="100")
        saved("GlassTransparency", 100)
        before, bounds, center = library(locate_tab=True)
        check_focus(before, center, bounds)
        open_settings(ui, ax)
        settings_page(ax, "Appearance")
        switch.click()
        switch.expect_checked()
        saved("GlassFullWorkspace", "true")
        after, new_bounds, _ = library()
        if bounds != new_bounds:
            raise AssertionError("Library geometry changed across restarts")
        x, y, w, h = bounds
        missed = []
        # Use Merino Dark's known pane fill to exclude opaque instance artwork,
        # labels and buttons. Also sample the same blank strips as merino_launcher.
        for area, box in (
            ("header", (x+164, y+52, x+224, y+62)),
            ("padding", (x+164, y+77, x+224, y+81)),
            ("pane", (x+30, y+h//3, x+w//2, y+h-50)),
            ("sidebar", (x+w-125, y+h//3, x+w-35, y+h-50)),
        ):
            original = before.crop(box)
            delta = ImageChops.difference(original, after.crop(box)).convert("L")
            samples = [d for color, d in zip(original.getdata(), delta.getdata())
                       if color == (13, 17, 23)]
            changed = sum(d >= 4 for d in samples)
            print(area, changed, "of", len(samples), "background pixels changed", flush=True)
            minimum = 150 if area in ("header", "padding") else 5000
            if len(samples) < minimum or changed < len(samples) // 2:
                missed.append(area)
        if missed:
            raise AssertionError("Glass scope did not change " + ", ".join(missed))
        open_settings(ui, ax)
        settings_page(ax, "Appearance")
        toggle_appearance(ui, ax, base, "GlassFullWorkspace", "Apply to panes and sidebar")
        transparency.run("fill", value="40")
        saved("GlassTransparency", 40)
        unchanged = []
        for label, low, high in controls:
            key = "Glass" + label
            print("Checking Glass slider", label, flush=True)
            slider = ax.get_by_id(key, name=label)
            slider.run("visible", role="AXSlider")
            slider.run("fill", value=str(low + 5))
            saved(key, low + 5)
            slider.focus()
            endpoint(115)
            ui.key("left")
            saved(key, low)
            before = frame()
            endpoint(119)
            ui.key("right")
            saved(key, high)
            # A slider thumb and readout alone cannot account for this area.
            delta = ImageChops.difference(before, frame()).convert("L")
            changed = sum(delta.histogram()[4:])
            print(label, "changed pixels", changed, flush=True)
            if changed < 5000:
                unchanged.append(label)
            ui.key("left")
            saved(key, high - 1)
        ui.stop(app, menu=False)
        appearance()
        glass.expect_checked()
        for label, _, high in controls:
            key = "Glass" + label
            slider = ax.get_by_id(key, name=label)
            slider.run("visible", role="AXSlider")
            slider.focus()
            ui.key("left")
            saved(key, high - 2)
        ax.get_by_id("preferences-appearance/InterfaceStyle/classic", name="Default").click()
        for label, _, _ in controls:
            ax.get_by_id("Glass" + label).expect_absent()
        switch.expect_absent()
        if unchanged:
            raise AssertionError("No broad live change for " + ", ".join(unchanged))
