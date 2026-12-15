# SPDX-License-Identifier: GPL-3.0-only
"""Refresh synthetic worlds in a signed-in Sheep instance."""

import base64
import gzip
import shlex
import struct
import subprocess

from ax import AXError
from ..instance_management.copy import fixture


def world_file(folder, name):
    name_bytes = name.encode("ascii")
    nbt = (
        b"\x0a\x00\x00\x0a\x00\x04Data\x08\x00\x09LevelName"
        + struct.pack(">H", len(name_bytes))
        + name_bytes
        + b"\x00\x00"
    )
    data = base64.b64encode(gzip.compress(nbt, mtime=0)).decode("ascii")
    path = shlex.quote(f"saves/{folder}")
    return f"mkdir -p {path}\nprintf '%s' {shlex.quote(data)} | /usr/bin/base64 -D > {path}/level.dat\n"


def guest_check(ui, script, failure):
    try:
        ui.shell(script)
    except subprocess.CalledProcessError as error:
        raise AssertionError(f"{failure} (guest status {error.returncode}).") from None


def set_filter(ui, field, before, after):
    try:
        field.fill(after, timeout=3)
    except AXError as error:
        if error.reason != "unsupported":
            raise
        field.run("value", value=before)
        field.focus()
        ui.key("meta-a")
        if after:
            ui.type(after)
        else:
            ui.key("bsp")
        print("Used keyboard input for the filter because AXValue is not writable.", flush=True)
    field.run("value", value=after)


def exercise(ui, app):
    with fixture(ui, app, "world_refresh") as root:
        base = root + r'''
            set -o pipefail
            test -d WoolSource && test ! -L WoolSource && test -f "WoolSource/$tag"
            cd WoolSource/.minecraft
        '''
        before, after = "Canopy Original", "Canopy Updated"
        removed, added, hidden = "Canopy Removed", "Canopy Added", "Meadow Reserve"
        guest_check(ui, base + world_file("Survivor", before) + world_file("Removed", removed)
                    + world_file("Hidden", hidden), "Could not seed disposable worlds")
        ui.launch(app)
        ax = ui.ax(app)
        ax.get_by_id("instance/WoolSource").click(45)
        ax.get_by_id("instance-sidebar", name="Selected instance: WoolSource").wait_until_visible()
        ax.get_by_id("sidebar-overview").click()
        nav = ax.get_by_id("editor-nav-Worlds", name="Worlds")
        nav.click()
        ax.get_by_id("editor-nav-Worlds", name="Worlds, selected").wait_until_visible()
        refresh = ax.get_by_id("instance-worlds-refresh", name="Refresh")
        refresh.wait_until_actionable(25)
        if not {"AXButton", "id", "AXPress"}.issubset(refresh.inspect()):
            raise AssertionError("Refresh should be an identified AX button with AXPress.")
        field = ax.get_by_id("instance-content-filter", name="Filter items")
        if "AXTextField" not in field.inspect():
            raise AssertionError("Expected an identified item filter.")

        def row(name):
            return ax.get_by_role("AXButton", name=name)

        for name in (before, removed, hidden):
            row(name).wait_until_visible()
        set_filter(ui, field, "", "canopy")
        row(hidden).expect_absent()
        try:
            row(removed).click(timeout=0)
        except AXError as error:
            if error.reason != "unsupported":
                raise
            ui.click(removed, exact=True)
            print("Selected the synthetic row visually because it has no AXPress.", flush=True)
        rename = ax.get_by_role("AXButton", name="Rename")
        rename.wait_until_visible()

        guest_check(ui, base + "mv saves/Removed removed-world\n" + world_file("Survivor", after)
                    + world_file("Added", added) + r'''
            cp -R saves saves-baseline
            cp ../instance.cfg instance-baseline
        ''', "Could not stage external changes to the disposable saves")
        for name in (before, removed):
            row(name).wait_until_visible()
        for name in (after, added):
            row(name).expect_absent()

        refresh.click()
        try:
            refresh.run("actionable", timeout=0)
        except AXError as error:
            if error.reason != "disabled":
                raise
            print("Refresh was disabled while the world list was loading.", flush=True)
            loading = ax.get_by_id("instance-worlds-status", name="Loading…")
            try:
                if "AXGroup" not in loading.inspect():
                    raise AssertionError("A loading refresh should expose an accessible status.")
            except AXError as error:
                if error.reason != "missing":
                    raise
                print("The loading status cleared before the next AX probe.", flush=True)
        else:
            print("The synthetic refresh completed before the next AX probe could see its busy state.",
                  flush=True)
        for name in (after, added):
            row(name).wait_until_visible()
        for name in (before, removed, hidden):
            row(name).expect_absent()
        refresh.wait_until_actionable()
        field.run("value", value="canopy")
        rename.expect_absent()
        set_filter(ui, field, "canopy", "")
        row(hidden).wait_until_visible()
        verify_disk = 'diff -qr saves-baseline saves >/dev/null && cmp -s instance-baseline ../instance.cfg'
        guest_check(ui, base + verify_disk, "Refreshing changed the tagged save tree or instance configuration")
        print("Refresh added and removed rows, reread level.dat metadata, preserved the filter, "
              "and cleared stale selection without changing the fixture on disk.", flush=True)

        guest_check(ui, base + "mv saves saves-parked", "Could not park the synthetic save tree")
        refresh.click()
        empty = ax.get_by_id("instance-worlds-status", name="No worlds")
        empty.wait_until_visible()
        row(after).expect_absent()
        if "AXGroup" not in empty.inspect():
            raise AssertionError("Empty Worlds should expose an accessible status.")

        guest_check(ui, base + "printf '%s' fixture > saves", "Could not create the invalid saves path")
        refresh.click()
        error = ax.get_by_id("instance-worlds-error")
        error.wait_until_visible()
        if "AXGroup" not in error.inspect():
            raise AssertionError("A failed refresh should expose an accessible alert.")
        guest_check(ui, base + r'''
            test -f saves && test ! -L saves && test "$(cat saves)" = fixture
            rm -- saves
            mv saves-parked saves
        ''', "The invalid saves path changed or the fixture could not be restored")
        refresh.click()
        for name in (after, added, hidden):
            row(name).wait_until_visible()
        error.expect_absent()
        empty.expect_absent()
        refresh.wait_until_actionable()
        guest_check(ui, base + verify_disk, "A refresh retry changed the tagged save tree or configuration")
        print("Verified missing-folder status, a recoverable error, and refresh after restoring the saves.",
              flush=True)
        ui.stop(app, menu=False)
