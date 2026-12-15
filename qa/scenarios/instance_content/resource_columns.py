# SPDX-License-Identifier: GPL-3.0-only
"""Persist resource columns and verify a scoped global change with disposable instances."""

from ax import AXError
from ..instance_management.copy import fixture
from ..instance_management.create_template import unchecked
from .reset_metadata_resource_packs import open_resource_packs, row
from .world_refresh import guest_check


def exercise(ui, app):
    with fixture(ui, app, "resource_columns") as root:
        base = root + r'''
            test -f "WoolSource/$tag" && test ! -L WoolSource
            prefs=../sheeplauncher.cfg
            test -f "$prefs" && test ! -L "$prefs"
            original="WoolSource/columns-original"
            key='^resourcepacks_Page\\ColumnsVisibility='
        '''
        guest_check(ui, base + r'''
            mkdir wooltwin
            touch "wooltwin/$tag"
            cp WoolSource/mmc-pack.json wooltwin/
            sed 's/name=WoolSource/name=WoolPeer/' WoolSource/instance.cfg > wooltwin/instance.cfg
            mkdir -p wooltwin/.minecraft/resourcepacks
            mkdir WoolSource/.minecraft/resourcepacks/Willow
            mkdir wooltwin/.minecraft/resourcepacks/Meadow
            for target in WoolSource/.minecraft/resourcepacks/Willow wooltwin/.minecraft/resourcepacks/Meadow; do
                printf '%s' '{"pack":{"pack_format":15,"description":"Synthetic columns"}}' > "$target/pack.mcmeta"
            done
            grep -E "$key" "$prefs" > "$original" || test $? = 1
            test "$(wc -l < "$original")" -le 1
        ''', "Could not prepare synthetic column peers")
        try:
            guest_check(ui, base + r'''sed -E -i '' "/$key/d" "$prefs"''', "Could not prepare scoped global preference")
            check_columns(ui, app, base)
        finally:
            if ui.process and ui.process.poll() is None:
                ui.stop(app, menu=False)
            guest_check(ui, base + r'''
                test -f "$original" && test ! -L "$original"
                sed -E -i '' "/$key/d" "$prefs"
                if test -s "$original"; then
                    grep -Fqx '[UI]' "$prefs" || printf '\n[UI]\n' >> "$prefs"
                    sed -i '' "/^\\[UI\\]$/r $original" "$prefs"
                fi
                { grep -E "$key" "$prefs" || test $? = 1; } | cmp -s - "$original" || exit 88
            ''', "The exact original global columns setting was not restored")
            print("Columns QA restored global setting", flush=True)


def check_columns(ui, app, base):
    ax = open_resource_packs(ui, app)
    columns = ax.get_by_id("installed-resource-columns", name="Columns")
    picker = ax.get_by_id("installed-resource-column-picker", name="Installed resource columns")
    override = ax.get_by_id("installed-resource-columns-override", name="Only in this instance")
    header = ax.get_by_id("installed-resource-sort-version")
    active = ax.get_by_id("installed-resource-sort-version", name="Version, ascending")
    fallback = ax.get_by_id("installed-resource-sort-name", name="Name, ascending")
    version = ax.get_by_id("installed-resource-column-version", name="Version")
    header.click()
    active.wait_until_actionable()
    columns.click()
    picker.wait_until_visible()
    for control, role in ((columns, "AXButton"), (picker, "AXGroup"), (override, "AXCheckBox")):
        if not {role, "id"}.issubset(control.inspect()):
            raise AssertionError("Missing expected picker accessibility role")
    for label in ("Version", "Last Modified", "Pack Format", "Provider", "Size", "File Name"):
        control = ax.get_by_id("installed-resource-column-" + label.lower().replace(" ", "-"), name=label)
        if not {"AXCheckBox", "AXPress", "id"}.issubset(control.inspect()):
            raise AssertionError("Missing accessible column checkbox")
    for fixed in ("name", "enable"):
        ax.get_by_id("installed-resource-column-" + fixed).expect_absent()
    unchecked(override)
    print("Columns QA override", flush=True)
    override.click()
    override.expect_checked()
    version.expect_checked()
    guest_check(ui, base + r'''
        sed -i '' '1a\
WoolColumns=external
' WoolSource/instance.cfg
        chmod 444 WoolSource/instance.cfg
    ''', "Could not stage a read-only fixture")
    try:
        version.click()
        ax.get_by_id("resource-pack-error", name="Could not save the resource column preferences. Check the configuration and try again.").wait_until_visible()
        version.expect_checked()
        active.wait_until_actionable()
    finally:
        guest_check(ui, base + "chmod 644 WoolSource/instance.cfg", "Could not restore the tagged config")
    version.click()
    header.expect_absent()
    fallback.wait_until_actionable()
    unchecked(version)
    print("Columns QA hidden active sort", flush=True)
    ui.stop(app, menu=False)
    ax = open_resource_packs(ui, app)
    fallback.wait_until_actionable()
    header.expect_absent()
    columns.click()
    override.expect_checked()
    unchecked(version)
    version.click()
    active.wait_until_actionable()
    version.expect_checked()
    override.click()
    override.wait_until_actionable()
    unchecked(override)
    guest_check(ui, base + r'''
        grep -q '^WoolColumns=external' WoolSource/instance.cfg
        ! grep -Eq "$key" "$prefs" || exit 76
    ''', "Override changed global columns or lost an unrelated field")
    print("Columns QA peer", flush=True)
    row(ax, 0, "Willow").click()
    print("Columns QA selected source", flush=True)
    def focus_window(marker):
        for _ in range(5):
            try:
                marker.wait_until_visible(1)
                return
            except AXError as error:
                if error.reason != "missing":
                    raise
            ui.shell("""osascript -l JavaScript -e 'ObjC.import("CoreGraphics"); for (const down of [true,false]) {let event=$.CGEventCreateKeyboardEvent(null,50,down); $.CGEventSetFlags(event,1048576); $.CGEventPost(0,event)}' >/dev/null""")
        raise AssertionError("Could not focus the synthetic peer window")
    focus_window(ax.get_by_id("instance/WoolSource"))
    print("Columns QA library", flush=True)
    ax.get_by_id("instance/wooltwin").click()
    ax.get_by_id("instance-sidebar", name="Selected instance: WoolPeer").wait_until_visible()
    ax.get_by_id("sidebar-overview").click()
    print("Columns QA peer editor", flush=True)
    ax.get_by_id("editor-nav-Resource Packs", name="Resource Packs").click()
    print("Columns QA peer page", flush=True)
    row(ax, 0, "Meadow").click()
    print("Columns QA peer row", flush=True)
    header.wait_until_actionable()
    columns.click()
    version.expect_checked()
    version.click()
    active.expect_absent()
    ax.get_by_id("installed-resource-sort-version", name="Version").expect_absent()
    row(ax, 0, "Meadow").expect_selected()
    focus_window(row(ax, 0, "Willow"))
    print("Columns QA source focus", flush=True)
    header.expect_absent()
    fallback.wait_until_actionable()
    row(ax, 0, "Willow").expect_selected()
    print("Columns QA inherited live", flush=True)
    override.click()
    override.expect_checked()
    active.wait_until_actionable()
    focus_window(row(ax, 0, "Meadow"))
    unchecked(override)
    size = ax.get_by_id("installed-resource-column-size", name="Size")
    size_header = ax.get_by_id("installed-resource-sort-size", name="Size")
    unchecked(size)
    size.click()
    size_header.wait_until_actionable()
    focus_window(row(ax, 0, "Willow"))
    size_header.expect_absent()
    override.expect_checked()
    active.wait_until_actionable()
    override.click()
    size_header.wait_until_actionable()
    header.expect_absent()
    row(ax, 0, "Willow").expect_selected()
    print("Columns QA isolation", flush=True)
    ui.stop(app, menu=False)
    ax = open_resource_packs(ui, app)
    columns.click()
    unchecked(override)
    unchecked(version)
    header.expect_absent()
    override.click()
    override.expect_checked()
    active.wait_until_actionable()
    guest_check(ui, base + r'''
        grep -Eq "$key" "$prefs"
        test "$(cat WoolSource/.minecraft/resourcepacks/check)" = original
        cmp -s WoolSource/.minecraft/resourcepacks/Willow/pack.mcmeta wooltwin/.minecraft/resourcepacks/Meadow/pack.mcmeta
    ''', "Expected persisted scoped global setting and untouched pack files")
