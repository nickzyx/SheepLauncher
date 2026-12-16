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
    "edit": "Reveal Edit only on group-name hover or keyboard focus and dismiss its menu",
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


def edit_menu(ui, ax):
    # Fold unrelated cards so the lower heading is in the visible viewport.
    ax.get_by_id("pane/0/group/").click()
    button = group_icon.options(ax, 2, "WoolPeer")
    button.wait_until_actionable()
    ax.get_by_role("AXButton", "Edit WoolPeer").wait_until_actionable()
    # The accessibility tree updates before the folded grid finishes repainting.
    ui.screen.mouseMove(3, 3)
    deadline = time.monotonic() + 12
    previous = None
    while time.monotonic() < deadline:
        x, y = ui.wait("WoolPeer", leftmost=True)
        if previous == (x, y):
            break
        previous = x, y
        time.sleep(.4)
    else:
        raise AssertionError("Group name did not settle after folding the grid")

    # A count sits beside Edit. Compare the small glyph region to its hidden
    # state rather than depending on OCR separating the label and count.
    from io import BytesIO
    from PIL import Image, ImageChops

    def area():
        time.sleep(.4)
        ui.words()
        return Image.open(BytesIO(ui.frame)).convert("RGB").crop((x + 5, y - 14, x + 98, y + 14))

    def changes(frame):
        diff = ImageChops.difference(hidden, frame).convert("L")
        return diff.point(lambda level: 255 if level > 20 else 0)

    ui.screen.mouseMove(x + 240, y)
    hidden = area()
    ui.screen.mouseMove(x - 8, y)
    deadline = time.monotonic() + 5
    text = changes(area())
    while not text.getbbox() and time.monotonic() < deadline:
        text = changes(area())
    left, top, right, bottom = text.getbbox() or (0, 0, 0, 0)
    if not (13 <= right - left <= 36 and 6 <= bottom - top <= 18):
        raise AssertionError(f"Expected plain Edit on title hover, changed region {text.getbbox()}")
    print("Group hover revealed Edit glyphs beside title", flush=True)
    ui.screen.mouseMove(x + 240, y)
    if changes(area()).getbbox():
        raise AssertionError("Edit remained visible beside the group name on mouse-out")
    # Start from a real pointer press. AX focus does not enter keyboard mode.
    ui.screen.mouseMove(x - 8, y)
    ui.screen.mousePress(1)
    ax.get_by_id("instance/Seed").expect_absent()
    ui.screen.mousePress(1)
    ax.get_by_id("instance/Seed").wait_until_visible()
    ui.screen.mouseMove(x + 240, y)

    def keyboard_edit():
        overlap = ImageChops.multiply(text, changes(area())).histogram()[255]
        return overlap >= text.histogram()[255] * .85

    ui.key("tab")
    if not keyboard_edit():
        raise AssertionError("Tab did not reveal the same Edit label as hover")
    ui.screen.keyDown("shift")
    try:
        ui.key("tab")
    finally:
        ui.screen.keyUp("shift")
    if keyboard_edit():
        raise AssertionError("Shift-Tab did not leave Edit")
    ui.key("tab")
    if not keyboard_edit():
        raise AssertionError("Tab did not restore Edit focus")
    print("Keyboard focus revealed the same Edit glyphs", flush=True)
    ui.key("enter")
    group_icon.menu_without_icons(ax)
    ui.key("esc")


def exercise(ui, app, action):
    icon = "stone" if action == "rename" else ""
    with group_icon.groups(ui, app, icon=icon) as (base, _):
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

        if action == "edit":
            edit_menu(ui, ax)
        elif action in ("display", "collapse"):
            caret = by_id("pane/0/group-caret/1", name="Toggle WoolGroup")
            caret.wait_until_actionable()
            ax.get_by_role("AXButton", "Toggle WoolGroup").wait_until_actionable()
            toggle = caret if action == "collapse" else header
            toggle.click()
            source.expect_absent()
            peer.wait_until_visible()
            if action == "collapse":
                restart()
                source.expect_absent()
                peer.wait_until_visible()
            toggle.click()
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
            group_icon.verify(ui, base, icon)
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
        if action == "rename":
            ui.shell(base + r'''
                test "$(plutil -extract groups.meadow.icon raw "$groups")" = stone
                test "$(plutil -extract groups.WoolPeer.icon raw "$groups")" = grass
            ''')
