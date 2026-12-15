# SPDX-License-Identifier: GPL-3.0-only
"""Verify the editor, conflict handling and real pack rendering in the guest."""
from io import BytesIO
import time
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
