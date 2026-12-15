# SPDX-License-Identifier: GPL-3.0-only
"""Exercise the native named-group menu with synthetic group and image data."""
from contextlib import contextmanager
from ax import AXError
from .copy import fixture
from .creation_icon import creation_fixture


@contextmanager
def groups(ui, app):
    with fixture(ui, app, "shortcut") as root, creation_fixture(ui, key_prefix="woolgroup" + "a" * 117) as (base, _, key):
        base = root + base + r'''
            groups=../instgroups.json
            test ! -L "$groups" && test -f "WoolSource/$tag" || exit 71
        '''
        ui.shell(base + r'''
            if [[ -e "$groups" ]]; then test -f "$groups"; cp -p "$groups" "$guard/groups"; fi
        ''')
        try:
            ui.shell(base + r'''
                printf '%s\n' '{"formatVersion":"1","groups":{"WoolGroup":{"hidden":false,"icon":"","instances":["WoolSource"]},"WoolPeer":{"hidden":false,"icon":"grass","instances":["Seed"]}}}' > "$groups"
            ''')
            yield base, key
        finally:
            if ui.process and ui.process.poll() is None:
                ui.key("esc")
                ui.stop(app, menu=False)
            ui.shell(base + r'''
                if test -f "$guard/groups"; then
                    cp -p "$guard/groups" "$groups"
                    cmp -s "$guard/groups" "$groups"
                else
                    rm -f -- "$groups"
                fi
                sync
            ''')


def verify(ui, base, expected):
    ui.shell(base + f"expected={expected}\n" + r'''
        test "$(plutil -extract groups.WoolGroup.icon raw "$groups")" = "$expected" || exit 72
        test "$(plutil -extract groups.WoolGroup.instances.0 raw "$groups")" = WoolSource || exit 73
        test "$(plutil -extract groups.WoolPeer.instances.0 raw "$groups")" = Seed || exit 74
        test "$(plutil -extract groups.WoolPeer.icon raw "$groups")" = grass || exit 75
        grep -Fxq iconKey=grass WoolSource/instance.cfg || exit 76
    ''')


def options(ax, index=1, group="WoolGroup"):
    return ax.get_by_id(f"pane/0/group-options/{index}", name="Options for " + group)


def open_picker(ui, ax):
    options(ax).click(35)
    item = ax.get_by_role("AXMenuItem", "Change Group Icon…")
    try:
        item.wait_until_actionable(1)
    except AXError as error:
        if error.reason not in ("window", "missing", "unsupported"):
            raise
        print("Group native menu uses in-memory visual input", flush=True)
        ui.click("Change Group Icon", exact=True)
    else:
        item.click()
    ax.get_by_id("group-icon-dialog", name="Change Group Icon: WoolGroup").wait_until_visible()
    return ax.within("group-icon-dialog")


def heading(ax, label):
    ax.get_by_id("pane/0/group-icon/1", name="Group icon: " + label).wait_until_visible(25)
    ax.get_by_id("pane/0/group-icon/2", name="Group icon: Grass").wait_until_visible()


def exercise(ui, app):
    with groups(ui, app) as (base, key):
        ui.launch(app)
        ax = ui.ax(app)
        ax.get_by_id("instance/WoolSource").wait_until_visible(45)
        options(ax, 0, "Ungrouped").click()
        ui.wait("Add Instance")
        if any("change group icon" in text.casefold() for text, _, _ in ui.words() + ui.enlarged_words()):
            raise AssertionError("Ungrouped unexpectedly offers a group icon")
        ui.key("esc")
        dialog = open_picker(ui, ax)
        use = dialog.get_by_id("group-icon-use")
        cancel = dialog.get_by_id("group-icon-cancel")
        stone = dialog.get_by_id("group-icon-built-in/stone")
        custom = dialog.get_by_role("AXRadioButton", name=key)
        use.expect_disabled()
        stone.click()
        stone.expect_checked()
        cancel.click()
        ax.get_by_id("group-icon-dialog").expect_absent()
        ax.get_by_id("pane/0/group-icon/1").expect_absent()
        verify(ui, base, "")
        print("Group cancellation and Ungrouped exclusion verified", flush=True)

        open_picker(ui, ax)
        use.expect_disabled()
        stone.click()
        use.click()
        heading(ax, "Stone")
        verify(ui, base, "stone")
        ui.stop(app, menu=False)
        ui.launch(app)
        options(ax).wait_until_actionable(45)
        heading(ax, "Stone")
        open_picker(ui, ax)
        stone.expect_checked()
        custom.click()
        custom.expect_checked()
        ui.key("esc")
        ax.get_by_id("group-icon-dialog").expect_absent()
        heading(ax, "Stone")
        verify(ui, base, "stone")
        print("Group built-in, restart and Escape verified", flush=True)

        open_picker(ui, ax)
        stone.expect_checked()
        custom.click()
        ui.shell(base + 'cmp -s "$guard/image" "$icon" && mv "$icon" "$guard/held"')
        use.click()
        dialog.get_by_id("group-icon-error", name="Choose a built-in or installed custom group icon.").wait_until_visible(25)
        verify(ui, base, "stone")
        ui.shell(base + 'test ! -e "$icon" && mv "$guard/held" "$icon"')
        print("Group stale custom rejected and prior icon retained", flush=True)
        custom.expect_checked()
        use.click()
        heading(ax, key)
        verify(ui, base, key)
        ui.stop(app, menu=False)
        ui.launch(app)
        options(ax).wait_until_actionable(45)
        heading(ax, key)
        open_picker(ui, ax)
        custom.expect_checked()
        cancel.click()
        ui.stop(app, menu=False)
        verify(ui, base, key)
        ui.shell(base + 'cmp -s "$guard/image" "$icon"')
        print("Group custom, restart and isolation verified", flush=True)


def remove(ui, app):
    with groups(ui, app) as (base, key):
        ui.launch(app)
        ax = ui.ax(app)
        menu_item = ax.get_by_role("AXMenuItem", "Remove Group Icon")
        change = ax.get_by_role("AXMenuItem", "Change Group Icon…")

        def empty():
            options(ax).wait_until_actionable(45)
            ax.get_by_id("pane/0/group-icon/1").expect_absent()
            ax.get_by_id("pane/0/group-icon/2", name="Group icon: Grass").wait_until_visible()
            ax.get_by_id("instance/WoolSource").wait_until_visible()
            options(ax).click()
            change.wait_until_actionable()
            menu_item.expect_absent()
            ui.key("esc")
            verify(ui, base, "")
            ui.shell(base + 'cmp -s "$guard/image" "$icon"')

        empty()
        options(ax, 0, "Ungrouped").click()
        ax.get_by_role("AXMenuItem", "Add Instance…").wait_until_actionable()
        menu_item.expect_absent()
        ui.key("esc")
        for selected, label in [("stone", "Stone"), (key, key)]:
            dialog = open_picker(ui, ax)
            use = dialog.get_by_id("group-icon-use")
            use.expect_disabled()
            choice = (dialog.get_by_role("AXRadioButton", name=key) if selected == key
                      else dialog.get_by_id("group-icon-built-in/stone"))
            choice.click()
            choice.expect_checked()
            use.click()
            heading(ax, label)
            options(ax).click()
            menu_item.wait_until_actionable()
            ui.key("esc")
            heading(ax, label)
            verify(ui, base, selected)
            options(ax).click()
            menu_item.click()
            empty()
            ui.stop(app, menu=False)
            ui.launch(app)
            empty()
            dialog = open_picker(ui, ax)
            dialog.get_by_id("group-icon-use").expect_disabled()
            dialog.get_by_role("AXRadioButton", name=key).wait_until_actionable()
            dialog.get_by_id("group-icon-cancel").click()
            ax.get_by_id("group-icon-dialog").expect_absent()
            print("Group removal, menu dismissal and restart verified for " +
                  ("custom" if selected == key else "built-in"), flush=True)
        ui.stop(app, menu=False)
        verify(ui, base, "")
