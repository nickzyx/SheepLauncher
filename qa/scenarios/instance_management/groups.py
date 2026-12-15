# SPDX-License-Identifier: GPL-3.0-only
"""Exercise group operations with two isolated members and a restored group file."""
from functools import partial
import subprocess
import time

from ax import AXError
from . import group_icon
from ..workspace import library_menu
from ..instance_content.resource_drag_drop import drag

ACTIONS = {
    "display": "Check headings and isolate members by folding each section",
    "create": "Create a group from the selected instance and verify its member",
    "assign": "Move the tagged card into an existing group with the picker",
    "unassign": "Remove membership without removing the instance",
    "drag": "Drag the tagged card onto the peer group and check persisted membership",
    "collapse": "Remember both folded and expanded states on restart",
    "rename": "Cancel and apply a group rename, preserving members",
    "remove": "Cancel and confirm group removal, retaining instance data",
    "create_instance": "Open creation from the group, check the selected group and cancel",
    "empty": "Create an empty group and verify it after restart",
}


def cases(scenario):
    for key, description in ACTIONS.items():
        yield scenario("instance_management.group_" + key, description,
                       partial(exercise, action=key), manages_app=True)


def menu(ui, ax, label):
    group_icon.options(ax).click()
    item = ax.get_by_role("AXMenuItem", label + "…")
    try:
        item.wait_until_actionable(1)
    except AXError as error:
        if error.reason not in ("window", "missing", "unsupported"):
            raise
        print("Native group menu requires in-memory visual input", flush=True)
        ui.click(label, exact=True)
    else:
        item.click()


def enter_name(ui, ax, label):
    # The dialog fields expose their value but lack AXSetValue.
    field = ax.get_by_role("AXTextField", label)
    field.wait_until_visible()
    ui.key("end")
    for _ in "WoolGroup":
        ui.screen.keyPress("bsp")
    field.run("value", value="")
    print("Group field cleared with keyboard", flush=True)
    ui.type("meadow")
    field.run("value", value="meadow")


def check_members(ui, base, action):
    target = {"create": "meadow", "rename": "meadow", "drag": "WoolPeer",
              "assign": "WoolPeer", "unassign": "", "remove": ""}.get(action, "WoolGroup")
    # Read the actual group file in the guest. Only a pass/fail leaves it.
    check = base + f'expected="{target}"\n' + r'''
        test -f "WoolSource/$tag" && test -f Seed/instance.cfg || exit 81
        grep -qx original WoolSource/.minecraft/saves/Example/check
        member() {
            plutil -extract "groups.$1.instances" json -o - "$groups" 2>/dev/null | grep -Fq "\"$2\""
        }
        member WoolPeer Seed || exit 82
        for group in WoolGroup WoolPeer meadow; do
            if [[ "$group" == "$expected" ]]; then
                member "$group" WoolSource || exit 83
            elif member "$group" WoolSource; then exit 84; fi
        done
    '''
    if action in ("rename", "remove"):
        check += 'if plutil -extract groups.WoolGroup json -o - "$groups" >/dev/null 2>&1; then exit 85; fi'
    if action == "empty":
        check += 'test "$(plutil -extract groups.meadow.instances json -o - "$groups")" = "[]"'
    try:
        ui.shell(check)
    except subprocess.CalledProcessError as error:
        raise AssertionError(f"Group {action} did not preserve the expected membership ({error.returncode})") from None


def exercise(ui, app, action):
    with group_icon.groups(ui, app) as (base, _):
        if action == "drag":
            ui.shell(base + """test -f "WoolSource/$tag" && sed -i '' 's/^name=WoolSource$/name=Meadow/' WoolSource/instance.cfg""")
        ui.launch(app)
        ax = ui.ax(app)
        by_id = ax.get_by_id
        source = by_id("instance/WoolSource")
        peer = by_id("instance/Seed")
        header = by_id("pane/0/group/WoolGroup", name="WoolGroup")
        other = by_id("pane/0/group/WoolPeer", name="WoolPeer")
        source.wait_until_actionable(45)
        peer.wait_until_visible()
        header.wait_until_actionable()
        other.wait_until_actionable()
        confirm = by_id("new-group-submit" if action == "empty" else "confirm-dialog")

        def restart():
            ui.stop(app, menu=False)
            ui.launch(app)
            other.wait_until_actionable(45)

        if action in ("display", "collapse"):
            header.click()
            source.expect_absent()
            peer.wait_until_visible()
            if action == "collapse":
                restart()
                source.expect_absent()
                peer.wait_until_visible()
            header.click()
            source.wait_until_visible()
            if action == "display":
                other.click()
                peer.expect_absent()
                source.wait_until_visible()
                other.click()
        elif action in ("create", "assign", "unassign"):
            source.click()
            by_id("sidebar-group").click()
            radio = partial(ax.get_by_role, "AXRadioButton")
            radio("WoolGroup").expect_checked()
            choice = radio({"create": "New Group…", "assign": "WoolPeer", "unassign": "Ungrouped"}[action])
            choice.click()
            choice.expect_checked()
            if action == "create":
                enter_name(ui, ax, "New group name")
            confirm.wait_until_visible()
            ui.key("enter")
        elif action == "empty":
            library_menu(ax, "new-group", "New Group")
            confirm.expect_disabled()
            ui.key("enter")
            confirm.expect_disabled()
            check_members(ui, base, "cancel")
            by_id("new-group-name").fill("meadow")
            confirm.click()
        elif action == "drag":
            print("Using in-memory card and header positions for pointer drag", flush=True)
            # Hide any unrelated cards so both grouped sections fit in the viewport.
            by_id("pane/0/group/").click()
            peer.click()
            start = ui.wait("Meadow", exact=True, leftmost=True)
            ui.screen.mouseMove(*start)
            ui.screen.mousePress(1)
            by_id("instance-sidebar", name="Selected instance: Meadow").wait_until_visible()
            print("Source card hit point verified", flush=True)
            target = ui.wait("WoolPeer", leftmost=True)
            if not (start[0] < 850 and target[0] < 850 and target[1] > start[1]):
                raise RuntimeError("Could not isolate the card and lower group heading")
            # Aim into the open section next to its first card, away from buttons.
            drag(ui, start, (target[0] + 175, target[1] + 38))
            ui.screen.mouseMove(80, 70)
            deadline = time.monotonic() + 8
            while True:
                try:
                    check_members(ui, base, action)
                    break
                except AssertionError:
                    if time.monotonic() >= deadline:
                        raise
                    time.sleep(.3)
            print("Dropped card membership persisted", flush=True)
            other.click()
            peer.expect_absent()
            print("Destination group folded", flush=True)
            source.expect_absent()
            other.click()
        elif action == "create_instance":
            menu(ui, ax, "Add Instance")
            by_id("creation-dialog").wait_until_visible()
            by_id("add-instance-group").click()
            by_id("creation-group/0", name="WoolGroup").expect_checked()
            by_id("creation-group/0").click()
            by_id("close-dialog").click()
            by_id("creation-dialog").expect_absent()
        elif action in ("rename", "remove"):
            label = "Rename Group" if action == "rename" else "Remove Group"
            menu(ui, ax, label)
            by_id("close-dialog").wait_until_visible()
            ui.key("esc")
            confirm.expect_absent()
            check_members(ui, base, "cancel")
            menu(ui, ax, label)
            if action == "rename":
                enter_name(ui, ax, "Group name")
            confirm.wait_until_visible()
            ui.key("enter")
        confirm.expect_absent()
        source.wait_until_visible()
        peer.wait_until_visible()
        restart()
        source.wait_until_visible()
        peer.wait_until_visible()
        if action in ("empty", "create", "rename"):
            by_id("pane/0/group/meadow", name="meadow").wait_until_visible()
        if action == "empty":
            library_menu(ax, "new-group", "New Group")
            enter_name(ui, ax, "Group name")
            ui.key("enter")
            ui.wait("already exists")
            ui.key("esc")
            confirm.expect_absent()
        if action in ("remove", "rename"):
            header.expect_absent()
        ui.stop(app, menu=False)
        check_members(ui, base, action)
