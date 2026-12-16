# SPDX-License-Identifier: GPL-3.0-only
"""Verify full-size instance notes, checked persistence, and stale writes."""

import shlex
from ax import AXError

from .world_refresh import guest_check
from ..instance_management.copy import fixture


def discard(ui, ax, field, previous):
    from io import BytesIO
    from PIL import Image
    import time
    x,y = map(int, ui.shell('"$HOME/SheepQA/runtime/window-bounds" editor-close').split())
    ui.words()
    image = Image.open(BytesIO(ui.frame)).convert("RGB")
    candidates = []
    for i in range(x-9,x+18):
        for j in range(y-7,y+19):
            r,g,b = image.getpixel((i,j))
            if r > 175 and r > g+60 and r > b+60:
                candidates.append((i,j))
    if len(candidates) >= 12:
        ui.screen.mouseMove(*(round(sum(a)/len(a)) for a in zip(*candidates)))
        time.sleep(.2)
        ui.screen.mousePress(1)
        print("Notes requested close via native red button.", flush=True)
        ax.get_by_role("AXButton", name="Discard Changes").click()
        field.expect_absent()
        print("Notes confirmed discard.", flush=True)
        return True
    print("Notes native control not visible.", flush=True)
    field.fill(previous)
    ax.get_by_id("instance-notes-save").expect_disabled()
    ax.get_by_id("instance-notes-refresh").click()
    print("Notes discarded by reverting draft and refreshing.", flush=True)
    return False


def exercise(ui, app, view=False):
    with fixture(ui, app, "notes_long", unique=True) as root:
        base = root + r'''
            test -d WoolSource && test ! -L WoolSource && test -f "WoolSource/$tag"
            cd WoolSource
            set -o pipefail
        '''
        original = "First synthetic note " + "a" * (70 * 1024) + " original end"
        changed = "First synthetic note " + "a" * (70 * 1024) + "\nRevised end — 音符"
        guest_check(ui, base + f'''
            printf '%s' {shlex.quote(original)} > original-notes
            printf 'notes=%s\n' {shlex.quote(original)} >> instance.cfg
        ''', "Could not create the disposable long notes")

        def open_notes(oversized=False, reopen=False):
            if not reopen:
                ui.launch(app)
            ax = ui.ax(app)
            ax.get_by_id("instance/WoolSource").click(45)
            ax.get_by_id("instance-sidebar", name="Selected instance: WoolSource").wait_until_visible()
            ax.get_by_id("sidebar-overview").click()
            ax.get_by_id("editor-nav-Notes", name="Notes").click()
            ax.get_by_id("editor-nav-Notes", name="Notes, selected").wait_until_visible()
            field = ax.get_by_id("instance-notes-field", name="Instance notes")
            if not oversized:
                field.wait_until_visible(25)
            return ax, field

        ax, field = open_notes()
        print("Notes editor open.", flush=True)
        field.run("value", value=original)
        print("Notes original verified.", flush=True)
        ax.get_by_id("instance-notes-copy", name="Copy Notes").click()
        guest_check(ui, base + "/usr/bin/pbpaste | cmp -s original-notes -",
                    "Copy Notes lost part of the original text")
        save = ax.get_by_id("instance-notes-save", name="Save Notes")
        save.expect_disabled()
        print("Notes clipboard verified.", flush=True)
        if view:
            ax.get_by_id("instance-notes-refresh", name="Refresh").click()
            field.run("value", value=original)
            ui.stop(app, menu=False)
            guest_check(ui, base + r"""
                sed '/^notes=/d' instance.cfg > replacement
                printf 'notes=' >> replacement
                /usr/bin/awk 'BEGIN { for (i=0;i<2049;i++) printf "%01024d",0; print "" }' >> replacement
                mv replacement instance.cfg
                cp instance.cfg expected-large
            """, "Could not prepare oversized synthetic notes")
            ax, field = open_notes(oversized=True)
            ax.get_by_id("instance-notes-status", name="The saved notes exceed the size this editor can open.").wait_until_visible(30)
            field.expect_absent()
            ax.get_by_id("instance-notes-save").expect_disabled()
            ui.stop(app, menu=False)
            guest_check(ui, base + "cmp -s expected-large instance.cfg", "Oversized notes were overwritten")
            print("Notes oversized read refused.", flush=True)
            return
        field.fill(changed)
        print("Notes draft changed.", flush=True)
        save.click()
        ax.get_by_id("instance-notes-result", name="Notes saved.").wait_until_visible()
        save.expect_disabled()
        ui.stop(app, menu=False)

        ax, field = open_notes()
        field.run("value", value=changed)
        print("Notes restart verified.", flush=True)
        save = ax.get_by_id("instance-notes-save", name="Save Notes")
        save.expect_disabled()
        field.fill(changed + "\nUnsaved synthetic edit")
        guest_check(ui, base + r'''
            awk 'BEGIN { old = 0 }
                 /^notes=/ { print "notes=External synthetic revision"; old++; next }
                 { print }
                 END { if (old != 1) exit 1 }' instance.cfg > external-cfg
            cp external-cfg instance.cfg
        ''', "Could not stage an external concurrent notes edit")
        ax.get_by_id("instance-notes-refresh").click()
        field.run("value", value=changed + "\nUnsaved synthetic edit")
        save.click()
        alert = ax.get_by_id(
            "instance-notes-result",
            name="The saved notes changed outside this editor. Reopen the instance before editing them.",
        )
        alert.wait_until_visible()
        print("Notes stale draft refused.", flush=True)
        guest_check(ui, base + "cmp -s external-cfg instance.cfg",
                    "Saving a stale draft overwrote the external notes")
        ax.get_by_id("instance-notes-save").wait_until_actionable()
        if not discard(ui, ax, field, changed):
            field.run("value", value="External synthetic revision")
        ui.stop(app, menu=False)

        ax, field = open_notes()
        field.run("value", value="External synthetic revision")
        ax.get_by_id("instance-notes-save", name="Save Notes").expect_disabled()
        field.fill("Synthetic pending revision")
        guest_check(ui, base + """
            sed '/^notes=/d' instance.cfg > removed-cfg
            cp removed-cfg instance.cfg
        """, "Could not remove the fixture notes key")
        ax.get_by_id("instance-notes-save").click()
        alert.wait_until_visible()
        print("Notes missing key rejected.", flush=True)
        ax.get_by_id("instance-notes-save").wait_until_actionable()
        if discard(ui, ax, field, "External synthetic revision"):
            ax, field = open_notes(reopen=True)
        field.run("value", value="")
        ax.get_by_id("instance-notes-save").expect_disabled()
        guest_check(ui, base + "cmp -s removed-cfg instance.cfg", "Removed notes unexpectedly changed")
        print("Notes same-session empty value verified.", flush=True)
        ui.stop(app, menu=False)
        print("Verified full long-note view and copy, multiline Unicode persistence after restart, "
              "and preservation of an external edit when discarding a rejected draft.", flush=True)
