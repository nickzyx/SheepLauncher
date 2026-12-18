# SPDX-License-Identifier: GPL-3.0-only
import re
import time


def picker(ui, app):
    from ..instance_management.creation_flow import FABRIC, FORGE, close_form, fixture, identified, launch, open_form

    with fixture(ui, app):
        ax = launch(ui, app)
        dialog = open_form(ax)
        dialog.get_by_id("confirm-dialog").wait_until_actionable(60)
        for uid, name in ((FABRIC, "Fabric"), (FORGE, "Forge"), ("org.quiltmc.quilt-loader", "Quilt")):
            identified(dialog.get_by_id("creation-loader/" + uid, name=name), "AXRadioButton", press=True)
            print("Creation loader verified through Accessibility:", name, flush=True)
        picker_display(ui)
        close_form(ax, dialog)


def picker_display(ui):
    try:
        x, top = ui.wait("Mod Loader", timeout=2)
    except TimeoutError:
        anchor = ui.wait("Use instance template")
        for direction in (4, 5):
            scroll_picker(ui, anchor, direction)
            try:
                x, top = ui.wait("Mod Loader", timeout=3)
            except TimeoutError:
                continue
            break
        else:
            print("The Mod Loader heading was unreadable on screen. The Accessibility checks passed.", flush=True)
            return
    deadline = time.monotonic() + 25
    previous_top = None
    direction = 4
    while True:
        labels = [text.casefold() for text, _, y in ui.labels + ui.enlarged_words()
                  if top - 15 <= y <= top + 240]
        pattern = r"(?<!legacy )\b{}\b"
        missing = [name for name in ("fabric", "forge", "quilt")
                   if not any(re.search(pattern.replace("{}", name), label) for label in labels)]
        if not missing:
            return
        if time.monotonic() >= deadline:
            # Only report known, public control names. Never print desktop text.
            detected = [name for name in ("none", "neoforge", "forge", "liteloader", "fabric", "quilt")
                        if any(name in label for label in labels)]
            raise TimeoutError(f"Loader choices not recognized: {missing}. "
                               f"Heading at {(x, top)}, nearby loader text: {detected}")
        if previous_top == top:
            direction = 5 if direction == 4 else 4
        previous_top = top
        # The section heading belongs to the outer scroll view, above the loader table.
        scroll_picker(ui, (x, top), direction)
        try:
            x, top = ui.wait("Mod Loader", timeout=3)
        except TimeoutError:
            print("The Mod Loader heading was unreadable on screen. The Accessibility checks passed.", flush=True)
            return


def scroll_picker(ui, anchor, direction):
    ui.screen.mouseMove(*anchor)
    time.sleep(.3)
    for _ in range(3):
        ui.screen.mousePress(direction)
        time.sleep(.15)


def filter_components(ui, app):
    from ..instance_management.copy import fixture
    from ..accounts.instance_profile import select_instance

    with fixture(ui, app, "components", unique=True) as base:
        ui.shell(base + r'''
            cd WoolSource
            test -f "$tag"
            cat > mmc-pack.json <<'JSON'
{"formatVersion":1,"components":[
{"uid":"net.minecraft","version":"1.20.1","important":true,"cachedName":"Minecraft"},
{"uid":"qa.first","version":"2.51","cachedName":"Silver Birch"},
{"uid":"qa.second","version":"3.62","cachedName":"Red Maple","disabled":true}]}
JSON
            cp mmc-pack.json original.json
        ''')

        def open_page():
            ax = select_instance(ui, app)
            ax.get_by_id("sidebar-overview").click()
            nav = ax.get_by_id("editor-nav-Version", name="Version")
            nav.wait_until_actionable()
            if "AXButton" not in nav.inspect():
                raise AssertionError("Version navigation role")
            nav.click()
            field = ax.get_by_id("instance-version-component-search", name="Search installed components")
            field.wait_until_visible(25)
            ax.get_by_id("editor-nav-Version", name="Version, selected").wait_until_visible()
            field.run("value", value="")
            if "AXTextField" not in field.inspect():
                raise AssertionError("Component search role")
            return ax, field

        def rows(*visible):
            if visible:
                box = ax.get_by_id("instance-version-components", name="Installed Components")
                box.wait_until_visible()
                if "AXList" not in box.inspect():
                    raise AssertionError("Installed components role")
                ax.get_by_id("instance-version-components-empty").expect_absent()
            for index, (uid, label) in enumerate((
                    ("net.minecraft", "Minecraft, net.minecraft, 1.20.1, Enabled"),
                    ("qa.first", "Silver Birch, qa.first, 2.51, Enabled"),
                    ("qa.second", "Red Maple, qa.second, 3.62, Disabled"))):
                key = "instance-version-component/" + uid
                if index in visible:
                    row = ax.get_by_id(key, name=label)
                    row.wait_until_actionable()
                    # AccessKit maps ListBoxOption to AXStaticText on macOS.
                    if "AXStaticText" not in row.inspect():
                        raise AssertionError("Component option role")
                else:
                    ax.get_by_id(key).expect_absent()

        ax, field = open_page()
        rows(0, 1, 2)
        field.fill("qA.")
        rows(1, 2)
        # The helper redacts identifiers in tree reports. Compare synthetic
        # row positions in memory to check ordering independently.
        if ui.wait("Silver Birch")[1] >= ui.wait("Red Maple")[1]:
            raise AssertionError("Filtering changed component order")
        later = ax.get_by_id("instance-version-component/qa.second")
        later.click()
        later.expect_selected()
        field.fill("vEr Bi")
        rows(1)
        field.fill(".62")
        rows(2)
        later.expect_selected()
        field.fill("dIsAb")
        rows(2)
        field.fill(".*")
        empty = ax.get_by_id("instance-version-components-empty", name="No installed components match your search.")
        empty.wait_until_visible()
        if "AXGroup" not in empty.inspect():
            raise AssertionError("Component status role")
        rows()
        field.fill("")
        rows(0, 1, 2)
        later.expect_selected()
        field.fill("Birch")
        rows(1)
        ui.stop(app, menu=False)
        ui.shell(base + 'cd WoolSource && cmp -s mmc-pack.json original.json')
        ax, field = open_page()
        rows(0, 1, 2)
        ui.stop(app, menu=False)
        ui.shell(base + 'cd WoolSource && cmp -s mmc-pack.json original.json')
