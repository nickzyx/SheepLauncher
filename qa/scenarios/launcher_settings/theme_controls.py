# SPDX-License-Identifier: GPL-3.0-only
"""Verify the editor, conflict handling and real pack rendering in the guest."""
from io import BytesIO
import time
from . import open_settings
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


def cancel_native_import(ui):
    # The native sheet can take several seconds to open on a cold VM.
    # It belongs to macOS, outside Sheep's AX tree.
    deadline = time.monotonic() + 20
    while time.monotonic() < deadline:
        labels = {word.strip().casefold() for word, _, _ in ui.words()}
        if "cancel" in labels and any(
                "select a theme zip" in word or word in {"downloads", "recents", "open"}
                for word in labels):
            ui.key("esc")
            return
        time.sleep(.25)
    raise AssertionError("Native theme import sheet did not appear")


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
        cancel_native_import(ui)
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
        press(ax, "icon-theme-more", "More")
        time.sleep(.5)
        ui.key("esc")
        press(ax, "import-icon-theme", "Import Theme…")
        cancel_native_import(ui)
        card.expect_selected()
        press(ax, "cancel-icon-theme", "Cancel")
        ax.get_by_id("apply-icon-theme").expect_disabled()
        ui.stop(app, menu=False)
        guest(ui, base + 'if grep -qx IconTheme=WoolPack "$localcfg"; then exit 72; fi')
        print("Custom SVG preview verified in memory, icon dialog and selection canceled", flush=True)


def settings_page(ax, label):
    button = ax.get_by_id("preferences-navigation/" + label, name=label)
    if not {"AXButton", "id", "AXPress"}.issubset(button.wait_until_actionable().inspect()):
        raise AssertionError("Settings navigation lacks button semantics")
    button.click()
    ax.get_by_id("launcher-settings-page", name=label).wait_until_visible()


def library_pane_colors(frame, x, y, name, expected):
    """Compare the 34px header and body in one frame anchored to Installed instances."""
    from PIL import ImageStat

    # The heading is above the first row. Sample past the pane title,
    # and take the dominant fill around the body label to exclude its text.
    header = ImageStat.Stat(frame.crop((x+110, y-49, x+170, y-39))).median
    body = ImageStat.Stat(frame.crop((x-35, y-11, x+35, y+11))).median
    if header != body or max(abs(a-b) for a, b in zip(body, expected)) > 1:
        raise AssertionError(f"{name} library header {header}, body {body}, expected {expected}")
    print(name, "library header and body RGB", header, body, flush=True)


def merino_launcher(ui, ax):
    from PIL import Image, ImageStat
    from ..workspace import library_tab_center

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
    title_x, title_y = ui.wait("Installed instances")
    frame = Image.open(BytesIO(ui.frame)).convert("RGB")
    library_pane_colors(frame, title_x, title_y, "Merino Dark", (13, 17, 23))
    # The straight left edge separates the outside gutter and the pane.
    expected = [(9, 13, 19), (42, 46, 51), (13, 17, 23)]
    for edge in range(max(1, title_x-150), title_x-35):
        strip = [ImageStat.Stat(frame.crop((col, title_y, col+1, title_y+90))).median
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
    ax.get_by_id("preferences-instance-sort").wait_until_actionable()
    field(ax, "launcher-settings-search", "Search launcher settings")
    card_x, card_y = ui.wait("Sort instances by")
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
    from ..workspace import library_tab_center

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
        toggle_appearance(ui, ax, base, "TintWithTheme", "Tint with theme")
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
                title_x, title_y = ui.wait("Installed instances")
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
