# SPDX-License-Identifier: GPL-3.0-only
"""Navigate the Sheep library with arrows, Home, and End on synthetic cards."""

from contextlib import contextmanager
from ax import AXError
import json
import uuid


@contextmanager
def navigation_fixture(ui, app, *, wrapped=False):
    prefix = "woolkey" + uuid.uuid4().hex[:6]
    base = f"prefix={prefix}\n" + r'''
        set -eu
        umask 077
        cd "$HOME/SheepQA/sheep/instances"
        test -f ../../.guest-only
        guard=".$prefix"
        groups=../instgroups.json
        settings="$HOME/Library/Application Support/Minecraft Workspace/Sheep/workspace/launcher-settings.json"
        test ! -L "$guard" && test ! -L "$groups" && test ! -L "$settings"
    '''
    def group(*numbers):
        return {"hidden": False, "instances": [prefix + str(number) for number in numbers]}

    base += "count=40\n" if wrapped else "count=8\n"
    groups = json.dumps({"formatVersion": "1", "groups": {
        "QA Card A": group(1, 2, 3),
        "QA Card B": group(4),
        "QA Card C": group(5),
        "QA Card D": group(6, 7, 8),
        **({"QA Card E": group(*range(9, 41))} if wrapped else {}),
    }}, separators=(",", ":"))
    ui.shell(base + r'''
        mkdir "$guard"
        if [[ -f "$groups" ]]; then cp -p "$groups" "$guard/groups"; fi
        if [[ -f "$settings" ]]; then cp -p "$settings" "$guard/settings"; fi
    ''')
    try:
        ui.shell(base + f"""printf '%s\\n' '{groups}' > "$groups"\n""" + r'''
            for number in $(seq 1 "$count"); do
                card="$prefix$number"
                mkdir "$card"
                touch "$card/$prefix"
                mkdir "$card/.minecraft"
                cp Seed/mmc-pack.json "$card/"
                label="Meadow $number"
                if [[ "$number" -ge 9 ]]; then label=$(printf "Willow %02d" "$number"); fi
                if [[ "$number" == 1 ]]; then label=Alpine; fi
                printf 'InstanceType=OneSix\nname=%s\niconKey=grass\n' "$label" > "$card/instance.cfg"
            done
        ''')
        yield base, prefix
    finally:
        if ui.process and ui.process.poll() is None:
            ui.stop(app, menu=False)
        ui.shell(base + r'''
            test -d "$guard" && test ! -L "$guard"
            for name in groups settings; do
                dest="$groups"
                if [[ "$name" == settings ]]; then dest="$settings"; fi
                if [[ -f "$guard/$name" ]]; then
                    cp -p "$guard/$name" "$dest"
                    cmp -s "$guard/$name" "$dest"
                else
                    rm -f -- "$dest"
                    test ! -e "$dest"
                fi
            done
            for number in $(seq 1 "$count"); do
                card="$prefix$number"
                if [[ -d "$card" ]]; then
                    test ! -L "$card" && test -f "$card/$prefix"
                    rm -rf -- "$card"
                fi
            done
            rm -rf -- "$guard"
        ''')


def exercise(ui, app):
    with navigation_fixture(ui, app, wrapped=True) as (base, prefix):
        ui.launch(app)
        ax = ui.ax(app)
        ax.get_by_id("instance/" + prefix + "1").wait_until_actionable(45)
        group = ax.get_by_id("pane/0/group/QA Card C", name="QA Card C").wait_until_actionable()
        fifth = ax.get_by_id("instance/" + prefix + "5", name="Meadow 5")
        # The persisted collapse preference lives outside instgroups.json.
        def collapsed():
            return ui.shell(base + r"""
                if test -f "$settings" && plutil -extract collapsed_groups json -o - "$settings" 2>/dev/null | grep -q '"QA Card C"'; then
                    echo collapsed
                else
                    echo expanded
                fi
            """) == "collapsed"
        if collapsed():
            print("Keyboard QA initial saved group collapsed", flush=True)
            fifth.expect_absent()
            group.click()
        else:
            print("Keyboard QA initial saved group expanded", flush=True)
        fifth.wait_until_actionable()
        group.click()
        ax.get_by_id("instance/" + prefix + "5").expect_absent()
        if not collapsed():
            raise AssertionError("Group did not persist its collapsed state")
        if not {"AXButton", "id", "AXPress"}.issubset(ax.get_by_id("instance/" + prefix + "1", name="Alpine").inspect()):
            raise AssertionError("Missing keyboard tile semantics")
        print("Keyboard QA cards ready", flush=True)
        first = ax.get_by_id("instance/" + prefix + "1")
        first.click()
        try:
            first.focus(1)
            print("Keyboard QA AX focus", flush=True)
        except AXError as error:
            if error.reason != "unsupported":
                raise
            print("Keyboard QA fallback to visible click", flush=True)
            ui.click("Alpine", leftmost=True)


        def selected(number):
            label = "Alpine" if number == 1 else f"Meadow {number}"
            ax.get_by_id("instance-sidebar", name="Selected instance: " + label).wait_until_visible()

        selected(1)
        ui.key("tab")
        ui.key("right")
        selected(3)
        ui.key("shift-tab")
        ui.key("left")
        selected(1)
        print("Tab and Shift-Tab moved keyboard focus between adjacent instances.", flush=True)
        for key, expected in (
            ("right", 2), ("end", 3), ("home", 1), ("end", 3),
            ("down", 4), ("down", 8),
            ("up", 4), ("up", 3), ("right", 4), ("right", 6), ("left", 4),
        ):
            print("Keyboard QA key " + key, flush=True)
            if key in ("home", "end"):
                code = {"home":115, "end":119}[key]
                ui.shell(f"""osascript -l JavaScript -e 'ObjC.import("CoreGraphics"); for (const down of [true,false]) $.CGEventPost(0,$.CGEventCreateKeyboardEvent(null,{code},down))' >/dev/null""")
            else:
                ui.key(key)
            selected(expected)
        print("Keyboard QA checking wrapped rows", flush=True)
        for i in range(6, 10):
            ui.key("right")
            label = f"Meadow {i}" if i < 9 else "Willow 09"
            ax.get_by_id("instance-sidebar", name="Selected instance: " + label).wait_until_visible()
        def end_key():
            ui.shell("""osascript -l JavaScript -e 'ObjC.import("CoreGraphics"); for (const down of [true,false]) $.CGEventPost(0,$.CGEventCreateKeyboardEvent(null,119,down))' >/dev/null""")

        def willow():
            value = ui.shell(base + r'''id=$(plutil -extract selected_instance raw "$settings")
                case "$id" in "$prefix"[0-9]|"$prefix"[0-9][0-9]) echo "${id#$prefix}" ;; *) exit 97 ;; esac''')
            n = int(value)
            assert 9 <= n <= 40
            ax.get_by_id("instance-sidebar", name=f"Selected instance: Willow {n:02d}").wait_until_visible()
            return n

        end_key()
        last = willow()
        assert 9 < last < 40
        ui.key("right")
        assert willow() == last + 1
        ui.key("left")
        assert willow() == last
        while last < 40:
            ui.key("right")
            end_key()
            current = willow()
            assert current > last
            last = current
        ui.key("right")
        ui.key("down")
        assert willow() == 40
        assert ui.wait("Willow 40", leftmost=True)[0] < 850
        print("Keyboard QA verified wrapped rows and edge", flush=True)
        ui.stop(app, menu=False)
        ui.shell(base + 'test "$(plutil -extract selected_instance raw "$settings")" = "$prefix"40')
        ui.launch(app)
        ax.get_by_id("instance-sidebar", name="Selected instance: Willow 40").wait_until_visible(45)
        ax.get_by_id("instance/" + prefix + "5").expect_absent()
        ui.stop(app, menu=False)
        print("Visual rows, collapsed group, edge behavior, and saved selection verified.", flush=True)


def context(ui, app):
    with navigation_fixture(ui, app) as (base, prefix):
        ui.launch(app)
        ax = ui.ax(app)
        ax.get_by_id("instance/" + prefix + "1").wait_until_actionable(45)
        if not {"AXButton", "id", "AXPress"}.issubset(ax.get_by_id("instance/" + prefix + "1", name="Alpine").inspect()):
            raise AssertionError("Missing keyboard tile semantics")
        print("Keyboard QA cards ready", flush=True)
        first = ax.get_by_id("instance/" + prefix + "1")
        first.click()
        try:
            first.focus(1)
            print("Keyboard QA AX focus", flush=True)
        except AXError as error:
            if error.reason != "unsupported":
                raise
            print("Keyboard QA fallback to visible click", flush=True)
            ui.click("Alpine", leftmost=True)
        ui.key("right")
        selected = ax.get_by_id("instance-sidebar", name=f"Selected instance: Meadow 2")
        selected.wait_until_visible()
        print("Keyboard QA shift f10", flush=True)
        ui.key("shift-f10")
        ui.wait("Copy Instance", exact=True)
        ui.type("rename")
        ui.key("enter")
        ax.get_by_id("confirm-dialog", name="Rename").wait_until_visible()
        ax.get_by_id("close-dialog").click()
        selected.wait_until_visible()
        ui.stop(app, menu=False)
        ui.shell(base + 'test "$(plutil -extract selected_instance raw "$settings")" = "$prefix"2')
