# SPDX-License-Identifier: GPL-3.0-only
"""Verify installed resource counts in a tagged, signed-in Sheep instance."""

import time

from ax import AXError
from ..accounts.instance_profile import select_instance
from ..instance_management.copy import fixture
from .world_refresh import guest_check, set_filter, world_file


def press(ui, locator, label):
    try:
        locator.click(timeout=0)
    except AXError as error:
        if error.reason != "unsupported":
            raise
        ui.click(label, exact=True)
        print(f"Used a visual press for the synthetic or static label {label!r} because AXPress is unavailable.",
              flush=True)


def exercise(ui, app):
    with fixture(ui, app, "resource_count") as root:
        base = root + r'''
            test -d WoolSource && test ! -L WoolSource && test -f "WoolSource/$tag"
            cd WoolSource/.minecraft
        '''
        guest_check(ui, base + world_file("CanopyWorld", "Canopy World") + r'''
            mkdir -p count-fixture coremods nilmods texturepacks datapacks saves/CanopyWorld/datapacks
            printf '%s\n' '{"pack":{"pack_format":15,"description":"Disposable count fixture"}}' > count-fixture/pack.mcmeta
            (cd count-fixture && /usr/bin/zip -q archive.zip pack.mcmeta)
            cp count-fixture/archive.zip mods/CanopyEast.jar
            cp count-fixture/archive.zip mods/CanopyWest.jar.disabled
            cp count-fixture/archive.zip mods/Meadow.jar
            cp count-fixture/archive.zip coremods/CountCore.jar
            cp count-fixture/archive.zip resourcepacks/CountResource.zip
            cp count-fixture/archive.zip resourcepacks/CountResourceOff.zip.disabled
            cp count-fixture/archive.zip shaderpacks/CountShader.zip.disabled
            cp count-fixture/archive.zip texturepacks/CountTexture.zip
            cp count-fixture/archive.zip datapacks/CountGlobal.zip
            cp count-fixture/archive.zip saves/CanopyWorld/datapacks/CountWorld.zip.disabled
        ''', "Could not prepare tagged resource archives")

        ax = select_instance(ui, app)
        ax.get_by_id("sidebar-overview").click()
        filter_items = ax.get_by_id("instance-content-filter", name="Filter items")

        def button(name):
            if name in ("CanopyEast.jar", "CanopyWest.jar", "Meadow.jar"):
                return ax.get_by_name(name)
            return ax.get_by_role("AXButton", name=name)

        def count(label):
            print(f"Expected resource status {label}", flush=True)
            status = ax.get_by_id("resource-count", name=label).wait_until_visible()
            traits = status.inspect()
            if "AXGroup" not in traits or "id" not in traits or "AXPress" in traits:
                raise AssertionError("Resource count must be an identified, read-only AX status.")

        def visit(label):
            print(f"Visiting editor page {label}", flush=True)
            ax.get_by_id(f"editor-nav-{label}").click()
            ax.get_by_id(f"editor-nav-{label}", name=f"{label}, selected").wait_until_visible()

        visit("Mods")
        count("3 installed, 2 enabled")
        set_filter(ui, filter_items, "", "meadow")
        count("1 search result")
        button("Meadow.jar").wait_until_visible()
        button("CanopyEast.jar").expect_absent()
        set_filter(ui, filter_items, "meadow", "Canopy.*")
        count("0 search results")
        set_filter(ui, filter_items, "Canopy.*", "  cAnOpY  ")
        count("2 search results")
        button("Meadow.jar").expect_absent()

        east, west = "CanopyEast.jar", "CanopyWest.jar"
        press(ui, button(east).wait_until_visible(), east)
        button("Disable").wait_until_visible()
        count("2 search results")
        button(west).wait_until_visible()
        position = ui.wait(west, exact=True)
        ui.screen.mouseMove(*position)
        time.sleep(.25)
        ui.screen.keyDown("shift")
        try:
            time.sleep(.25)
            ui.screen.mouseDown(1)
            time.sleep(.15)
            ui.screen.mouseUp(1)
            time.sleep(.25)
        finally:
            ui.screen.keyUp("shift")
        print("Used Shift-click for range selection because the AX driver cannot send a modified press.", flush=True)
        count("2 items selected")
        ax.get_by_id("installed-resource-details").expect_absent()
        button(east).expect_selected()
        button(west).expect_selected()

        set_filter(ui, filter_items, "  cAnOpY  ", "")
        count("3 installed, 2 enabled")
        button("Enable").expect_absent()
        button("Meadow.jar").wait_until_visible()
        press(ui, button(west), west)
        press(ui, button("Enable").wait_until_visible(), "Enable")
        count("3 installed and enabled")
        guest_check(ui, base + r'''
            test ! -e mods/CanopyWest.jar.disabled
            cmp -s mods/CanopyWest.jar count-fixture/archive.zip
        ''', "Enabling the selected mod did not persist")

        press(ui, button(west).wait_until_visible(), west)
        press(ui, button("Disable").wait_until_visible(), "Disable")
        count("3 installed, 2 enabled")
        press(ui, button(west).wait_until_visible(), west)
        press(ui, button("Move to Trash").wait_until_visible(), "Move to Trash")
        press(ui, button("Cancel").wait_until_visible(), "Cancel")
        count("3 installed, 2 enabled")
        guest_check(ui, base + r'''
            test ! -e mods/CanopyWest.jar
            for archive in mods/CanopyEast.jar mods/CanopyWest.jar.disabled mods/Meadow.jar; do
                cmp -s "$archive" count-fixture/archive.zip
            done
        ''', "Disabling or canceling removal changed the archives unexpectedly")
        print("Verified totals, literal filter and selection precedence, persisted enable and disable, and canceled removal.",
              flush=True)

        press(ui, button("Core Mods").wait_until_visible(), "Core Mods")
        count("1 installed and enabled")
        press(ui, button("Nil Mods").wait_until_visible(), "Nil Mods")
        count("0 installed and enabled")
        for section, label in (
            ("Resource Packs", "2 installed, 1 enabled"),
            ("Shader Packs", "1 installed, 0 enabled"),
            ("Texture Packs", "1 installed and enabled"),
            ("Data Packs", "1 installed and enabled"),
        ):
            visit(section)
            count(label)
        for section in ("Screenshots", "Servers", "Other Logs"):
            visit(section)
            ax.get_by_id("resource-count").expect_absent()
        visit("Worlds")
        ax.get_by_id("resource-count").expect_absent()
        press(ui, button("Canopy World").wait_until_visible(), "Canopy World")
        ax.get_by_id("world-data-packs").click()
        count("1 installed, 0 enabled")
        press(ui, button("Global Packs").wait_until_visible(), "Global Packs")
        count("1 installed and enabled")
        print("Verified the other mods and pack sections, including distinct world and global data-pack counts.", flush=True)

        guest_check(ui, base + r'''
            mv mods count-fixture/mods
            printf 'fixture' > mods
        ''', "Could not stage a synthetic resource folder error")
        visit("Mods")
        count("Resource counts unavailable")
        guest_check(ui, base + r'''
            test -f mods && test ! -L mods && test "$(cat mods)" = fixture
            rm -- mods
            mv count-fixture/mods mods
        ''', "Could not restore the tagged resource folder")
        visit("Resource Packs")
        count("2 installed, 1 enabled")
        visit("Mods")
        count("3 installed, 2 enabled")
        print("Verified unavailable counts on a folder error and recovered counts after reopening.", flush=True)
        ui.stop(app, menu=False)
