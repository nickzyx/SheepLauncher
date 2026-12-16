# SPDX-License-Identifier: GPL-3.0-only
"""Exercise the library background menu and verify an empty group after restart."""
import time

from . import library_menu, open_creation, window_controls
from ..instance_management.group_icon import groups, verify


def exercise(ui, app):
    with groups(ui, app) as (base, _):
        ui.launch(app)
        ax = ui.ax(app)
        ax.get_by_id("instance/WoolSource").wait_until_visible(45)
        for old_id in ("new-group", "add-instance", "import-url", "import-instance", "settings"):
            ax.get_by_id(old_id).expect_absent()
        menu = ax.get_by_id("pane/0/library-menu", name="Library actions")
        ax.get_by_id("pane/0/library", name="Installed instances").wait_until_visible()
        # Use the empty pane padding just left of the group headers.
        x, y = window_controls(ui)
        ui.screen.mouseMove(x - 41, y + 130)
        time.sleep(.2)
        ui.screen.mousePress(3)
        menu.wait_until_visible()
        ax.get_by_id("pane/0/library-menu/new-instance", name="New Instance").wait_until_actionable()
        ax.get_by_id("pane/0/library-menu/new-group", name="New Group").wait_until_actionable()
        ui.key("esc")
        menu.expect_absent()

        creation = open_creation(ax)
        menu.expect_absent()
        creation.get_by_id("close-dialog", name="Cancel").click()
        ax.get_by_id("creation-dialog").expect_absent()

        def open_group():
            library_menu(ax, "new-group", "New Group")
            ax.get_by_id("new-group-dialog", name="Create Group").wait_until_visible()
            group = ax.within("new-group-dialog")
            group.get_by_id("new-group-submit", name="Create Group").expect_disabled()
            group.get_by_id("new-group-name", name="Group name").fill("WoolNewGroup")
            return group

        group = open_group()
        group.get_by_id("new-group-cancel", name="Cancel").click()
        ax.get_by_id("new-group-dialog").expect_absent()
        ui.shell(base + r'''
            if plutil -extract groups.WoolNewGroup json "$groups" >/dev/null 2>&1; then
                exit 78
            fi
        ''')

        group = open_group()
        group.get_by_id("new-group-submit", name="Create Group").click()
        ax.get_by_id("new-group-dialog").expect_absent()
        heading = ax.get_by_id("pane/0/group/WoolNewGroup", name="WoolNewGroup")
        heading.wait_until_visible()
        ui.stop(app, menu=False)
        ui.shell(base + r'''
            test "$(plutil -extract groups.WoolNewGroup.instances json -o - "$groups")" = '[]' || exit 78
        ''')
        verify(ui, base, "")
        ui.launch(app)
        heading.wait_until_visible(45)
        print("Library mouse and AX menu, creation cancel, and empty group restart verified", flush=True)
