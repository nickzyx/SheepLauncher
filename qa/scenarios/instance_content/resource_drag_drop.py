# SPDX-License-Identifier: GPL-3.0-only
"""Copy a disposable resource pack from Finder onto the Sheep resource table."""

import time

from ..instance_management.copy import fixture
from .reset_metadata_resource_packs import open_resource_packs, row
from .world_refresh import guest_check


def drag(ui, start, target, *, cancel=False):
    ui.screen.mouseMove(*start)
    time.sleep(.15)
    ui.screen.mouseDown(1)
    try:
        for step in range(1, 21):
            ui.screen.mouseMove(*(round(a + (b - a) * step / 20) for a, b in zip(start, target)))
            time.sleep(.035)
        time.sleep(.45)
        if cancel:
            ui.key("esc")
    finally:
        ui.screen.mouseUp(1)
    time.sleep(.6)


def exercise(ui, app):
    with fixture(ui, app, "resource_drag_drop", unique=True) as root:
        base = root + 'test -f "WoolSource/$tag" && cd WoolSource/.minecraft\n'
        disk = r'''
            test -f WoolDrop/Juniper.zip && test ! -L WoolDrop/Juniper.zip
            test "$(cat resourcepacks/check)" = original
        '''
        guest_check(ui, base + r'''
            mkdir WoolDrop
            printf '%s' '{"pack":{"pack_format":15,"description":"Synthetic Juniper"}}' > pack.mcmeta
            /usr/bin/zip -q WoolDrop/Juniper.zip pack.mcmeta
        ''', "Could not prepare the tagged Finder source")
        ax = open_resource_packs(ui, app)
        add = ax.get_by_id("installed-resource-add", name="Add Local…")
        add.wait_until_actionable()
        ax.get_by_id("installed-resource-list", name="Installed resources").wait_until_visible()
        print("Drop QA empty table", flush=True)
        target = ui.wait("Drop local files here")
        def drop(file, *, cancel=False, many=False, empty=False):
            reveal = "Alder.zip" if file == "Zinnia.zip" else file
            guest_check(ui, base + f'/usr/bin/open -R "$PWD/WoolDrop/{reveal}"\n',
                        "Could not reveal the synthetic archive in Finder")
            ui.wait("WoolDrop")
            ui.key("meta-2")
            title = ui.wait("WoolDrop")
            if title[1] < target[1] + 75 or title[1] > 680:
                drag(ui, title, (title[0], min(660, target[1] + 140)))
                title = ui.wait("WoolDrop")
            if title[1] <= target[1]:
                raise RuntimeError("Finder obscured the drop zone")
            if empty:
                ui.wait("Drop local files here", timeout=6)

            label = file.split(".")[0].casefold()
            for _ in range(10):
                source = next(((x, y) for text, x, y in ui.words()
                               if label in text.casefold() and y > title[1] + 32), None)
                if source:
                    break
            if not source:
                raise RuntimeError("Synthetic Finder source not visible")
            if many:
                ui.shell(base + r"""
                    /usr/bin/osascript -l JavaScript -e '
                        ObjC.import("AppKit")
                        function run(argv) {
                            if (argv.length !== 2) throw Error("Expected a synthetic pair")
                            const urls = $(argv.map(p => $.NSURL.fileURLWithPath($(p))))
                            $.NSWorkspace.sharedWorkspace.activateFileViewerSelectingURLs(urls)
                        }' "$PWD"/WoolDrop/* >/dev/null
                """)
                time.sleep(.7)
                from io import BytesIO
                from PIL import Image
                ui.words()
                image = Image.open(BytesIO(ui.frame)).convert("RGB")
                x, y = source
                selected = [any(b > r + 45 and b > g + 10 for r, g, b in
                                (image.getpixel((xx, yy)) for xx in range(x, min(x+90, image.width), 4)))
                            for yy in range(max(0, y-7), min(y+52, image.height))]
                print("Drop QA multi selection visible", sum(selected), flush=True)
                if sum(selected) < 25:
                    ui.screen.keyDown("shift")
                    time.sleep(.22)
                    ui.screen.keyPress("down")
                    time.sleep(.22)
                    ui.screen.keyUp("shift")
            drag(ui, source, target, cancel=cancel)
            # Only close a frontmost Finder window known to contain this fixture.
            if ui.shell("""osascript -l JavaScript -e 'ObjC.import("AppKit"); ObjC.unwrap($.NSWorkspace.sharedWorkspace.frontmostApplication.bundleIdentifier) === "com.apple.finder" ? "finder" : "other"'""") == "finder":
                ui.wait("WoolDrop", exact=True)
                ui.key("meta-w")
            print("Drop QA native gesture", file, cancel, many, flush=True)

        drop("Juniper.zip", cancel=True, empty=True)
        guest_check(ui, base + disk + 'test ! -e resourcepacks/Juniper.zip\n',
                    "Canceling a Finder drag changed the resource directory")
        add.wait_until_actionable()
        drop("Juniper.zip", empty=True)
        row(ax, 0, "Juniper.zip").wait_until_visible()
        guest_check(ui, base + disk + r'''
            test -f resourcepacks/Juniper.zip && test ! -L resourcepacks/Juniper.zip
            cmp -s WoolDrop/Juniper.zip resourcepacks/Juniper.zip
            test "$(stat -f %i WoolDrop/Juniper.zip)" != "$(stat -f %i resourcepacks/Juniper.zip)"
        ''', "The installed pack must be a separate copy of the source archive")
        print("Drop QA empty destination installed", flush=True)
        drop("Juniper.zip")
        ax.get_by_id("resource-pack-error", name="The destination already contains content with this name.").wait_until_visible()
        guest_check(ui, base + disk + r'''
            cmp -s WoolDrop/Juniper.zip resourcepacks/Juniper.zip
            mv WoolDrop/Juniper.zip original.zip
            cp original.zip WoolDrop/Alder.zip
            printf 'invalid' > WoolDrop/Zinnia.txt
        ''', "Duplicate replacement or fixture preparation failed")
        drop("Alder.zip", many=True)
        print("Drop QA partial published", ui.shell(base + 'if test -e resourcepacks/Alder.zip; then echo yes; fi') == "yes", flush=True)
        ax.get_by_id("resource-pack-error", name="The selected entry is not supported or is a link.").wait_until_visible()
        guest_check(ui, base + r'''
            test ! -e resourcepacks/Alder.zip && test ! -e resourcepacks/Zinnia.txt || exit 71
            cmp -s original.zip resourcepacks/Juniper.zip
            mv WoolDrop/Zinnia.txt Zinnia.txt
            ln -s ../original.zip WoolDrop/Zinnia.zip
        ''', "Mixed rejection published part of the batch")
        ax.get_by_id("editor-nav-Texture Packs").click()
        ax.get_by_id("editor-nav-Resource Packs").click()
        row(ax, 0, "Juniper.zip").wait_until_visible()
        ax.get_by_id("resource-pack-error").expect_absent()
        drop("Zinnia.zip")
        ax.get_by_id("resource-pack-error", name="The selected entry is not supported or is a link.").wait_until_visible()
        guest_check(ui, base + r'''
            test ! -e resourcepacks/Zinnia.zip && test ! -e resourcepacks/original.zip || exit 72
            test -L WoolDrop/Zinnia.zip && unlink WoolDrop/Zinnia.zip
            cp original.zip WoolDrop/Cedar.zip
        ''', "A linked source was followed")
        drop("Alder.zip", many=True)
        row(ax, 0, "Alder.zip").wait_until_visible()
        row(ax, 1, "Cedar.zip").wait_until_visible()
        ax.get_by_id("resource-pack-error").expect_absent()
        guest_check(ui, base + r'''
            for pack in Alder Cedar; do
                cmp -s "WoolDrop/$pack.zip" "resourcepacks/$pack.zip"
                test "$(stat -f %i WoolDrop/$pack.zip)" != "$(stat -f %i resourcepacks/$pack.zip)"
            done
            cmp -s original.zip resourcepacks/Juniper.zip
            test "$(cat resourcepacks/check)" = original
        ''', "Multi-drop failed its disk comparison")
        print("Finder drag used the native mouse gesture because AX has no file-drop action.", flush=True)


def local_add(ui, app, *, kind):
    from .reset_metadata_resource_types import SCOPES, open_scope
    from .world_refresh import world_file
    import uuid
    _, prefix, target, extension = (("Resource Packs", "resource-pack", "resourcepacks", "zip")
                                    if kind == "resource_packs" else SCOPES[kind])
    with fixture(ui, app, "resource_picker") as root:
        folder = "/private/tmp/wooladd" + uuid.uuid4().hex[:10]
        archive = "juniper." + extension
        base = root + 'test -f "WoolSource/$tag" && cd WoolSource/.minecraft || exit 61\n'
        base += f'src="{folder}"\ntarget="{target}"\narchive="{archive}"\n'
        if kind == "world_data_packs":
            guest_check(ui, base + world_file("CanopyWorld", "Canopy World"), "Could not prepare a tagged world")
        guest_check(ui, base + r'''
            mkdir "$src"
            touch "$src/$tag"
            printf '%s' '{"pack":{"pack_format":15,"description":"Synthetic Juniper"}}' > "$src/pack.mcmeta"
            (cd "$src" && /usr/bin/zip -q juniper.zip pack.mcmeta)
            if [[ "$archive" != juniper.zip ]]; then mv "$src/juniper.zip" "$src/$archive"; fi
            test ! -e "$target/$archive" && test ! -L "$target/$archive"
        ''', "Preparing local add source failed")
        try:
            ax = open_resource_packs(ui, app) if kind == "resource_packs" else open_scope(ui, app, kind)
            print("Drop QA page ready", flush=True)
            add = ax.get_by_id("installed-resource-add", name="Add Local…")
            add.wait_until_actionable()
            if not {"id", "AXButton", "AXPress"}.issubset(add.inspect()):
                raise AssertionError("Missing Add Local action")
            table = ax.get_by_id("installed-resource-list", name="Installed resources")
            table.wait_until_visible()
            if not {"id", "AXGroup"}.issubset(table.inspect()):
                raise AssertionError("Missing installed resource group")
            add.click()
            print("Drop QA waiting for picker", flush=True)
            ui.wait("Cancel", exact=True)
            ui.key("esc")
            add.wait_until_actionable()
            guest_check(ui, base + 'test ! -e "$target/$archive"', "Cancel unexpectedly installed an archive")
            add.click()
            print("Drop QA picker reopened", flush=True)
            ui.wait("Cancel", exact=True)
            ui.key("meta-shift-g")
            ui.key("meta-a")
            ui.type(folder + "/" + archive)
            time.sleep(.8)
            ui.key("enter")
            time.sleep(.8)
            ui.key("enter")
            ax.get_by_id(prefix + "-row/0", name=archive).wait_until_visible(15)
            guest_check(ui, base + r'''
                test -f "$target/$archive" && test ! -L "$target/$archive" || exit 64
                cmp -s "$src/$archive" "$target/$archive"
                test "$(stat -f %i "$src/$archive")" != "$(stat -f %i "$target/$archive")"
                if [[ "$target" != datapacks ]]; then test ! -e "datapacks/$archive"; fi
            ''', "Add Local did not create the expected independent archive")
            print("Drop QA native picker and installed copy verified for " + kind, flush=True)
        finally:
            ui.shell(base + r'''
                test -f "$src/$tag" && test ! -L "$src" || exit 68
                rm -rf -- "$src"
            ''')
