# SPDX-License-Identifier: GPL-3.0-only
"""Exercise the native named-group menu with synthetic group and image data."""
from contextlib import contextmanager
from .copy import fixture
from .creation_icon import creation_fixture


@contextmanager
def groups(ui, app, *, icon=""):
    with fixture(ui, app, "shortcut") as root, creation_fixture(ui, key_prefix="woolgroup" + "a" * 117) as (base, _, key):
        base = root + base + r'''
            groups=../instgroups.json
            test ! -L "$groups" && test -f "WoolSource/$tag" || exit 71
        '''
        ui.shell(base + r'''
            if [[ -e "$groups" ]]; then test -f "$groups"; cp -p "$groups" "$guard/groups"; fi
        ''')
        try:
            selected = key if icon == "custom" else icon
            ui.shell(base + f"selected={selected}\n" + r'''
                printf '%s\n' '{"formatVersion":"1","groups":{"WoolGroup":{"hidden":false,"icon":"'"$selected"'","instances":["WoolSource"]},"WoolPeer":{"hidden":false,"icon":"grass","instances":["Seed"]}}}' > "$groups"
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
    return ax.get_by_id(f"pane/0/group-options/{index}", name="Edit " + group)


def menu_without_icons(ax, *, named=True):
    def item(label):
        return ax.get_by_role("AXMenuItem", label)

    item("Add Instance…").wait_until_actionable()
    if named:
        item("Rename Group…").wait_until_actionable()
        item("Remove Group…").wait_until_actionable()
    item("Change Group Icon…").expect_absent()
    item("Remove Group Icon").expect_absent()


def retained(ui, app, icon):
    with groups(ui, app, icon=icon) as (base, key):
        for _ in range(2):
            ui.launch(app)
            ax = ui.ax(app)
            ax.get_by_id("instance/WoolSource").wait_until_visible(45)
            for index, title in enumerate(("Ungrouped", "WoolGroup", "WoolPeer")):
                ax.get_by_id(f"pane/0/group-icon/{index}").expect_absent()
                options(ax, index, title).click()
                menu_without_icons(ax, named=index != 0)
                ui.key("esc")
                ax.get_by_id("group-icon-dialog").expect_absent()
            ui.stop(app, menu=False)
            verify(ui, base, key if icon == "custom" else icon)
            ui.shell(base + 'cmp -s "$guard/image" "$icon"')


def exercise(ui, app):
    retained(ui, app, "custom")


def remove(ui, app):
    retained(ui, app, "stone")
