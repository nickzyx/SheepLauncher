# SPDX-License-Identifier: GPL-3.0-only
"""Restore the last explicit Sheep library selection by stable instance ID."""
import subprocess
import uuid

from ..workspace import tab_count


def selected(ax, key, name, *, click=False):
    tile = ax.get_by_id("instance/" + key, name=name)
    tile.wait_until_actionable(45)
    if click:
        tile.click()
    print("Selection checking", name, "after click" if click else "without click", flush=True)
    # AccessKit macOS gates AXSelected on item-like roles. An AXButton has
    # no selected state there, so require the matching selected sidebar.
    traits = tile.inspect()
    if "AXButton" in traits:
        print("Selection via AX sidebar because AXButton lacks AXSelected", flush=True)
    else:
        tile.expect_selected()
    ax.get_by_id("instance-sidebar", name="Selected instance: " + name).wait_until_visible()


def persisted(ui, base, key):
    try:
        ui.shell(base + r'''
            test -f "$settings" && test ! -L "$settings" || exit 65
        ''' + (f'''test "$(plutil -extract selected_instance raw "$settings")" = {key}''' if key else
               r'''grep -Eq '"selected_instance"[[:space:]]*:[[:space:]]*null([,[:space:]]|$)' "$settings"'''))
    except subprocess.CalledProcessError:
        raise AssertionError("Saved library selection did not match the expected ID or null state.") from None


def exercise(ui, app):
    if app != "sheep":
        raise ValueError("Only Sheep is supported")
    ident = uuid.uuid4().hex
    base = "tag=selection-" + ident + r'''
        set -eu
        umask 077
        cd "$HOME/SheepQA/sheep/instances"
        test -f ../../.guest-only
        settings="$HOME/Library/Application Support/Minecraft Workspace/Sheep/workspace/launcher-settings.json"
        backup="$settings.$tag"
        fixture=ZuluSelection${tag#selection-}
        first=AAASelection${tag#selection-}
    '''
    fixture = "ZuluSelection" + ident
    first = "AAASelection" + ident
    remove = r'''
        if [[ -e "$fixture" ]]; then
            test -d "$fixture" && test ! -L "$fixture" && test -f "$fixture/$tag" || exit 67
            rm -rf -- "$fixture"
            test ! -e "$fixture"
        fi
    '''
    previous = ui.shell(base + r'''
        if [[ -e "$fixture" || -L "$fixture" || -e "$first" || -L "$first" ]]; then echo occupied; exit; fi
        if [[ -e "$backup" || -L "$backup" || -L "$settings" ]]; then echo unsafe; exit; fi
        if ! grep -qx 'name=WoolTest' Seed/instance.cfg; then echo seed; exit; fi
        if [[ -e "$settings" ]]; then
            test -f "$settings"
            cp -p "$settings" "$backup"
            echo saved
        else
            echo absent
        fi
    ''')
    if previous not in ("saved", "absent"):
        reason = previous if previous in ("occupied", "unsafe", "seed") else "unknown"
        raise RuntimeError(f"Could not safely snapshot the workspace settings ({reason})")
    try:
        ui.shell(base + r'''
            mkdir "$fixture"
            touch "$fixture/$tag"
            mkdir "$fixture/.minecraft"
            cp Seed/mmc-pack.json "$fixture/"
            printf 'InstanceType=OneSix\nname=ZuluOriginal\niconKey=grass\n' > "$fixture/instance.cfg"
            printf '{}\n' > "$settings"
        ''')
        ui.launch(app)
        ax = ui.ax(app)
        selected(ax, "Seed", "WoolTest", click=True)
        persisted(ui, base, "Seed")
        ui.click("Tab", exact=True)
        ui.click("New Tab")
        tab_count(ui, 2)
        selected(ax, fixture, "ZuluOriginal", click=True)
        persisted(ui, base, fixture)
        ui.click("Tab", exact=True)
        ui.click("Close Tab")
        tab_count(ui, 1)
        selected(ax, "Seed", "WoolTest")
        persisted(ui, base, fixture)
        print("Selection independent across panes and last explicit choice saved", flush=True)
        ui.stop(app, menu=False)
        ui.shell(base + r'''
            test -f "$fixture/$tag" && test ! -L "$fixture/instance.cfg" || exit 67
            sed -i '' 's/^name=ZuluOriginal$/name=ZuluRenamed/' "$fixture/instance.cfg"
        ''')
        ui.launch(app)
        selected(ui.ax(app), fixture, "ZuluRenamed")
        persisted(ui, base, fixture)
        print("Selection restored by stable ID after display name change", flush=True)
        ui.stop(app, menu=False)
        ui.shell(base + remove + r'''
            mkdir "$first"
            touch "$first/$tag"
            mkdir "$first/.minecraft"
            cp Seed/mmc-pack.json "$first/"
            printf 'InstanceType=OneSix\nname=AAAFirst\niconKey=grass\n' > "$first/instance.cfg"
        ''')
        ui.launch(app)
        ui.ax(app).get_by_id("instance/Seed").wait_until_actionable(45)
        persisted(ui, base, None)
        print("Selection missing ID cleared on disk", flush=True)
        selected(ui.ax(app), first, "AAAFirst")
        ui.ax(app).get_by_id("instance/" + fixture).expect_absent()
        ui.stop(app, menu=False)
        persisted(ui, base, None)
        print("Selection fell back to the first sorted tile and missing saved ID was cleared", flush=True)
    finally:
        if ui.process and ui.process.poll() is None:
            ui.stop(app, menu=False)
        ui.shell(base + r'''
            test ! -L "$settings" || exit 67
        ''' + (r'''
            test -f "$backup" && test ! -L "$backup" || exit 67
            cp -p "$backup" "$settings"
            cmp -s "$settings" "$backup"
            rm -- "$backup"
        ''' if previous == "saved" else r'''
            rm -f -- "$settings"
            test ! -e "$settings"
        ''') + remove + 'fixture=$first\n' + remove)
        print("Selection fixture removed and original workspace settings restored", flush=True)
