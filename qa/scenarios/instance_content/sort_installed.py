# SPDX-License-Identifier: GPL-3.0-only
"""Sort the installed resource table and reopen the signed-in app."""

import time
from ax import AXError

from ..instance_management.copy import fixture
from .reset_metadata_resource_packs import open_resource_packs, row
from .world_refresh import guest_check


def exercise(ui, app):
    with fixture(ui, app, "sort_installed") as root:
        base = root + 'test -f "WoolSource/$tag" && cd WoolSource/.minecraft\n'
        guest_check(ui, base + r'''
            mkdir sort-fixture
            # Use this fixture's own default visibility independently of inherited preferences.
            grep 'resourcepacks_Page.*ColumnsVisibility=' ../../../sheeplauncher.cfg > sort-fixture/before || test $? = 1
            printf '%s' '{"pack":{"pack_format":15,"description":"Synthetic sort fixture"}}' > sort-fixture/pack.mcmeta
            (cd sort-fixture && /usr/bin/zip -q Clover.zip pack.mcmeta)
            cp sort-fixture/Clover.zip resourcepacks/Clover.zip
            cp sort-fixture/Clover.zip resourcepacks/Juniper.zip
            cp sort-fixture/Clover.zip resourcepacks/Maple.zip.disabled
            touch -t 202301010000 resourcepacks/Maple.zip.disabled
            touch -t 202201010000 resourcepacks/Juniper.zip
            touch -t 202401010000 resourcepacks/Clover.zip
        ''', "Could not seed the tagged archives")

        def assert_order(first, second):
            first_y = ui.wait(first, exact=True)[1]
            second_y = ui.wait(second, exact=True)[1]
            if first_y >= second_y:
                raise AssertionError("The synthetic rows did not appear in the expected order")

        ax = open_resource_packs(ui, app)
        columns = ax.get_by_id("installed-resource-columns")
        columns.click()
        local = ax.get_by_id("installed-resource-columns-override")
        local.click()
        local.expect_checked()
        for key in ["version", "provider", "pack-format", "last-modified"]:
            option = ax.get_by_id("installed-resource-column-" + key)
            try:
                option.expect_checked(0)
            except AXError as error:
                if error.reason != "unchecked":
                    raise
                option.click()
                option.expect_checked()
            ax.get_by_id("installed-resource-sort-" + key).wait_until_actionable()
        columns.click()
        print("Sort QA active local headers", flush=True)
        name_id = "installed-resource-sort-name"
        date_id = "installed-resource-sort-last-modified"
        ascending = ax.get_by_id(name_id, name="Name, ascending")
        descending = ax.get_by_id(name_id, name="Name, descending")
        date_ascending = ax.get_by_id(date_id, name="Last Modified, ascending")
        ascending.wait_until_actionable()
        assert_order("Clover.zip", "Juniper.zip")
        selected = row(ax, 0, "Clover.zip")
        if not {"AXButton", "AXPress", "id"}.issubset(ascending.inspect()):
            raise AssertionError("Missing accessible sort header")
        print("Sort QA read-only save", flush=True)
        guest_check(ui, base + r'''
            sed -i '' '1a\
WoolSortCheck=external
' ../instance.cfg
            chmod 444 ../instance.cfg
        ''', "Could not protect the tagged config")
        try:
            ascending.click()
            ax.get_by_id("resource-pack-error", name="Could not save the resource sort order. Check the instance configuration and try again.").wait_until_visible()
            ascending.wait_until_actionable()
            assert_order("Clover.zip", "Juniper.zip")
        finally:
            guest_check(ui, base + "chmod 644 ../instance.cfg", "Could not restore the tagged config")
        print("Sort QA retry", flush=True)
        ascending.click()
        descending.wait_until_actionable()
        assert_order("Juniper.zip", "Clover.zip")
        for key, title in (("version", "Version"), ("provider", "Provider"), ("pack-format", "Pack Format"), ("enable", "Status")):
            header_id = "installed-resource-sort-" + key
            header = ax.get_by_id(header_id, name=title)
            print("Sort QA header " + key, flush=True)
            ax.get_by_id(header_id).wait_until_visible()
            header.wait_until_actionable()
            if not {"AXButton", "AXPress", "id"}.issubset(header.inspect()):
                raise AssertionError("Missing accessible sort action")
            header.click()
            ax.get_by_id(header_id, name=title + ", ascending").wait_until_actionable()
        assert_order("Maple.zip", "Clover.zip")
        selected.click()
        selected.expect_selected()
        # The selected name also appears in the details, so check its selection via AX.
        ax.get_by_id(date_id, name="Last Modified").click()
        date_ascending.wait_until_actionable()
        selected.expect_selected()
        guest_check(ui, base + r'''
            grep -q '^WoolSortCheck=external' ../instance.cfg
            { grep 'resourcepacks_Page.*ColumnsVisibility=' ../../../sheeplauncher.cfg || test $? = 1; } | cmp -s - sort-fixture/before || exit 73
            cmp -s sort-fixture/Clover.zip resourcepacks/Maple.zip.disabled
            cmp -s sort-fixture/Clover.zip resourcepacks/Clover.zip
            cmp -s sort-fixture/Clover.zip resourcepacks/Juniper.zip
            test "$(cat resourcepacks/check)" = original
        ''', "Sorting changed installed resources")
        print("Sort QA section", flush=True)
        ax.get_by_id("editor-nav-Mods").click()
        ascending.wait_until_actionable()
        ui.stop(app, menu=False)
        ax = open_resource_packs(ui, app)
        ax.get_by_id(date_id, name="Last Modified, ascending").wait_until_actionable()
        assert_order("Juniper.zip", "Clover.zip")
        print("Sort QA range", flush=True)
        row(ax, 1, "Juniper.zip").click()
        position = ui.wait("Clover.zip", exact=True)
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
        for index, title in enumerate(("Clover.zip", "Juniper.zip", "Maple.zip")):
            row(ax, index, title).expect_selected()
        guest_check(ui, base + "grep -q '^WoolSortCheck=external' ../instance.cfg", "An unrelated setting was lost")
        print("Observed row order visually because the AX helper does not expose geometry.", flush=True)
