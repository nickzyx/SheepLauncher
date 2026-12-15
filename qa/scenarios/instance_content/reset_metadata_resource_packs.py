# SPDX-License-Identifier: GPL-3.0-only
"""Reset update sidecars for disposable resource packs in signed-in Sheep."""

import time

from ..accounts.instance_profile import select_instance
from ..instance_management.copy import fixture
from .world_refresh import guest_check


def open_resource_packs(ui, app):
    ax = select_instance(ui, app)
    ax.get_by_id("sidebar-overview").click()
    ax.get_by_id("editor-nav-Resource Packs").click()
    ax.get_by_id("editor-nav-Resource Packs", name="Resource Packs, selected").wait_until_visible()
    return ax


def row(ax, index, name):
    return ax.get_by_id(f"resource-pack-row/{index}", name=name)


def select_row(ax, index, name):
    selected = row(ax, index, name)
    selected.click()
    selected.expect_selected()


def select_range(ui, ax):
    select_row(ax, 1, "Birch Tracked")
    end = row(ax, 2, "Canopy Tracked")
    end.wait_until_visible()
    position = ui.wait("Canopy Tracked", exact=True)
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
    row(ax, 1, "Birch Tracked").expect_selected()
    end.expect_selected()


SETUP = r'''
    mkdir reset-fixture resourcepacks/.index
    for pack in Aster Birch Canopy Reserve; do
        printf '{"pack":{"pack_format":15,"description":"%s synthetic pack"}}\n' "$pack" > reset-fixture/pack.mcmeta
        (cd reset-fixture && /usr/bin/zip -q "$pack.zip" pack.mcmeta)
        suffix=
        if [[ "$pack" == Canopy ]]; then suffix=.disabled; fi
        cp "reset-fixture/$pack.zip" "resourcepacks/$pack.zip$suffix"
        cat > "reset-fixture/$pack.pw.toml" <<EOF
name = "$pack Tracked"
filename = "$pack.zip"
x-prismlauncher-lock-update = true

[download]
mode = "url"
url = "https://example.invalid/$pack.zip"
hash-format = "sha512"
hash = "synthetic"

[update.modrinth]
mod-id = "test-$pack"
version = "test-version-$pack"
EOF
        cp "reset-fixture/$pack.pw.toml" "resourcepacks/.index/$pack.pw.toml"
    done
'''

CHECK_DISK = r'''
    check_packs() {
        for pack in Aster Birch Canopy Reserve; do
            suffix=
            opposite=.disabled
            if [[ "$pack" == Canopy ]]; then suffix=.disabled; opposite=; fi
            path="resourcepacks/$pack.zip$suffix"
            test -f "$path" && test ! -L "$path" || return 51
            cmp -s "reset-fixture/$pack.zip" "$path" || return 52
            path="resourcepacks/$pack.zip$opposite"
            test ! -e "$path" && test ! -L "$path" || return 53
        done
        test "$(cat resourcepacks/check)" = original
    }
    check_metadata() {
        local pack path
        for pack in Aster Birch Canopy Reserve; do
            path="$1/$pack.pw.toml"
            if [[ " $2 " == *" $pack "* ]]; then
                test ! -e "$path" && test ! -L "$path" || return 54
            else
                test -f "$path" && test ! -L "$path" || return 55
                cmp -s "reset-fixture/$pack.pw.toml" "$path" || return 56
            fi
        done
    }
    check_packs
'''


def check_disk(ui, base, missing, phase):
    guest_check(
        ui,
        base + CHECK_DISK + f'\ncheck_metadata resourcepacks/.index "{missing}"\n',
        f"Resource packs or metadata did not match after {phase}",
    )


def exercise(ui, app):
    with fixture(ui, app, "reset_metadata_resource_packs") as root:
        base = root + r'''
            test -d WoolSource && test ! -L WoolSource && test -f "WoolSource/$tag"
            cd WoolSource/.minecraft
            test -d resourcepacks && test ! -L resourcepacks
        '''
        guest_check(ui, base + SETUP, "Could not prepare the tagged resource packs and update sidecars")
        check_disk(ui, base, "", "fixture setup")

        ax = open_resource_packs(ui, app)
        reset_id = "resource-pack-reset-metadata"
        reset_name = "Reset Update Metadata"
        reset = ax.get_by_id(reset_id, name=reset_name)
        status_id = "resource-pack-reset-status"
        row(ax, 0, "Aster Tracked").wait_until_visible()
        reset.expect_absent()
        print("Reset phase initial selection", flush=True)
        select_row(ax, 0, "Aster Tracked")
        ax.get_by_id("installed-resource-open-homepages").wait_until_actionable()
        if not {"AXButton", "id", "AXPress"}.issubset(reset.inspect()):
            raise AssertionError("Reset Update Metadata must be an identified AX button with AXPress.")
        print("Reset phase reset action", flush=True)
        reset.click()
        ax.get_by_id(status_id, name="Update metadata reset.").wait_until_visible()
        row(ax, 0, "Aster.zip").wait_until_visible()
        row(ax, 0, "Aster Tracked").expect_absent()
        check_disk(ui, base, "Aster", "the single reset")

        select_row(ax, 0, "Aster.zip")
        ax.get_by_id("installed-resource-open-homepages").expect_disabled()
        print("Reset phase reset action", flush=True)
        reset.click()
        ax.get_by_id(status_id, name="No saved update metadata to reset.").wait_until_visible()
        check_disk(ui, base, "Aster", "resetting a pack with no metadata")
        print("Verified single reset and repeat reset with unchanged pack archives.", flush=True)

        select_range(ui, ax)
        print("Used Shift-click for range selection because the guest AX driver cannot send a modified press.",
              flush=True)
        print("Reset phase reset action", flush=True)
        reset.click()
        cancel = ax.get_by_role("AXButton", name="Cancel")
        confirm = ax.get_by_role("AXButton", name=reset_name)
        print("Reset phase bulk dialog", flush=True)
        confirm.wait_until_actionable()
        cancel.click()
        cancel.expect_absent()
        reset.wait_until_actionable()
        row(ax, 1, "Birch Tracked").expect_selected()
        row(ax, 2, "Canopy Tracked").expect_selected()
        check_disk(ui, base, "Aster", "canceling the bulk reset")

        print("Reset phase reset action", flush=True)
        reset.click()
        print("Reset phase bulk confirmation", flush=True)
        confirm.click()
        ax.get_by_id(status_id, name="Update metadata reset.").wait_until_visible()
        row(ax, 1, "Birch.zip").wait_until_visible()
        row(ax, 2, "Canopy.zip").wait_until_visible()
        row(ax, 3, "Reserve Tracked").wait_until_visible()
        check_disk(ui, base, "Aster Birch Canopy", "confirming the bulk reset")
        print("Verified bulk cancellation and confirmation through the native alert.", flush=True)
        ui.stop(app, menu=False)

        ax = open_resource_packs(ui, app)
        for index, name in enumerate(("Aster.zip", "Birch.zip", "Canopy.zip", "Reserve Tracked")):
            row(ax, index, name).wait_until_visible()
        check_disk(ui, base, "Aster Birch Canopy", "restarting Sheep")

        guest_check(ui, base + r'''
            test -d resourcepacks/.index && test ! -L resourcepacks/.index
            mv resourcepacks/.index reset-fixture/parked-index
            ln -s ../reset-fixture/parked-index resourcepacks/.index
        ''', "Could not stage a symlink at the tagged metadata directory")
        print("Reset phase linked directory", flush=True)
        select_row(ax, 3, "Reserve Tracked")
        ax.get_by_id(reset_id, name=reset_name).click()
        ax.get_by_id("resource-pack-error", name="Could not open the resource pack metadata folder.").wait_until_visible()
        guest_check(ui, base + CHECK_DISK + r'''
            test -L resourcepacks/.index
            test "$(readlink resourcepacks/.index)" = ../reset-fixture/parked-index
            check_metadata reset-fixture/parked-index "Aster Birch Canopy"
            rm -- resourcepacks/.index
            mv reset-fixture/parked-index resourcepacks/.index
        ''', "Reset followed or changed the linked metadata, or altered a pack")
        ui.stop(app, menu=False)
        check_disk(ui, base, "Aster Birch Canopy", "recovering the real metadata directory")
        print("Verified restart persistence and rejection of a symlinked update metadata directory.", flush=True)
