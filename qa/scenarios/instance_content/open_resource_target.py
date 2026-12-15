# SPDX-License-Identifier: GPL-3.0-only
import subprocess
from ax import AXError
from .online_resource_common import content_fixture
from .world_refresh import guest_check, set_filter, world_file


def exercise(ui, app):
    if not hasattr(ui, "os_import_result"):
        try:
            run(ui, app)
        except Exception as error:
            ui.os_import_result = error
            raise
        ui.os_import_result = True
    if ui.os_import_result is not True:
        raise ui.os_import_result


def run(ui, app):
    with content_fixture(ui, app, "open_resource_target", fabric=True) as base:
        guest_check(ui, base + world_file("Draft", "Wool Draft") + r'''
            mv mods ../original-mods
            mkdir -p Incoming/{assets,data,shaders}
            cd Incoming
            printf '%s' '{"schemaVersion":1,"id":"qa_canopy","version":"1.0","name":"QA Canopy","environment":"*","depends":{"fabricloader":"*"}}' > fabric.mod.json
            zip -q Canopy.jar fabric.mod.json
            printf invalid > Invalid.zip
            printf '%s' '{"pack":{"pack_format":15,"description":"QA"}}' > pack.mcmeta
            touch assets/marker data/marker shaders/marker
            zip -qr Aspen.zip pack.mcmeta assets
            zip -qr Spruce.zip pack.mcmeta data
            zip -qr Shade.zip shaders
            printf 'Legacy' > pack.txt
            zip -q Legacy.zip pack.txt
            (cd ../saves && zip -qr ../Incoming/Forest.zip Draft)
        ''', "Could not prepare the synthetic local resources")
        ui.app = app
        ui.process = subprocess.Popen([*ui.remote, base + r'''
            rt="$HOME/SheepQA/runtime"
            exec /usr/bin/open -W -a "$rt/SheepLauncher.app" --env "SHEEP_DATA_DIR=$HOME/SheepQA/sheep" --env "DYLD_FRAMEWORK_PATH=$rt/lib" --env "DYLD_LIBRARY_PATH=$rt/lib" --env "QT_PLUGIN_PATH=$rt/plugins" --env "QT_QPA_PLATFORM_PLUGIN_PATH=$rt/plugins/platforms" "$PWD/Incoming/Canopy.jar"
        '''], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        ax = ui.ax(app)
        dialog = ax.within("resource-target-dialog")
        search = dialog.get_by_id("resource-target-search")
        source = dialog.get_by_role("AXRadioButton", name="WoolSource · 1.20.1")
        submit = dialog.get_by_id("resource-target-submit", name="Import")
        cancel = dialog.get_by_id("resource-target-cancel", name="Cancel")
        done = dialog.get_by_id("resource-target-cancel", name="Done")

        def send(name):
            guest_check(ui, base + f'/usr/bin/open -a "$HOME/SheepQA/runtime/SheepLauncher.app" "$PWD/Incoming/{name}"',
                        "LaunchServices could not send a synthetic archive")
        def ready(kind="mod", name="Canopy.jar"):
            file = dialog.get_by_id("resource-target-file", name=f"{kind} · {name}")
            file.wait_until_visible(35)
            if not {"AXStaticText", "id"}.issubset(file.inspect()):
                raise AssertionError("Resource file marker has the wrong role")
            search.wait_until_visible()
        def choose():
            set_filter(ui, search, "", "WoolSource")
            source.click()
            source.expect_checked()
            if not {"AXRadioButton", "id", "AXPress"}.issubset(source.inspect()):
                raise AssertionError("Missing resource radio action")
        def imported():
            submit.click()
            dialog.get_by_id("resource-target-status", name="Resource imported.").wait_until_visible(35)
            done.click()
            done.expect_absent()
        def refused(message):
            submit.click()
            dialog.get_by_id("resource-target-error", name=message).wait_until_visible(15)
            cancel.click()
            cancel.expect_absent()

        ready()
        source.wait_until_visible()
        show = dialog.get_by_id("resource-target-show-all", name="Show All Instances")
        show.click()
        show.expect_checked()
        peer = dialog.get_by_role("AXRadioButton", name="WoolTest · 1.21.1")
        peer.click()
        peer.expect_checked()
        source.click()
        source.expect_checked()
        try:
            peer.expect_checked(0)
        except AXError as error:
            if error.reason != "unchecked":
                raise
        else:
            raise AssertionError("Two import targets remained selected")
        show.click()
        cancel.click()
        cancel.expect_absent()
        guest_check(ui, base + "test ! -e mods/Canopy.jar", "Cancel wrote resource")
        send("Invalid.zip")
        dialog.get_by_id("resource-target-status", name="This file is not a supported Minecraft resource.").wait_until_visible(25)
        done.click()
        done.expect_absent()
        for change, command in (
            ("source", "mv Incoming/Canopy.jar Incoming/held.jar && cp Incoming/held.jar Incoming/Canopy.jar"),
            ("link", "mv Incoming/Canopy.jar Incoming/replaced.jar && ln -s held.jar Incoming/Canopy.jar"),
            ("target", "cp ../instance.cfg ../instance.new && mv ../instance.new ../instance.cfg"),
            ("root", 'cd ../.. && test ! -e "../held-$tag" && mv WoolSource "../held-$tag" && cp -R "../held-$tag" WoolSource && mv "../held-$tag" "WoolSource/held-$tag"'),
        ):
            send("Canopy.jar")
            ready()
            choose()
            guest_check(ui, base + command, "Could not change tagged fixture")
            refused("The destination changed. Open the resource again and choose an instance." if change in ("target", "root")
                    else "The resource changed. Open the file again before importing it.")
            guest_check(ui, base + "test ! -e mods && test ! -L mods", "Stale import was accepted")
            if change == "root":
                guest_check(ui, base + 'test ! -e "../held-$tag/.minecraft/mods"', "Original root changed")
            if change == "link":
                guest_check(ui, base + "test -L Incoming/Canopy.jar && unlink Incoming/Canopy.jar && mv Incoming/replaced.jar Incoming/Canopy.jar", "Could not restore tagged source")
        send("Canopy.jar")
        ready()
        set_filter(ui, search, "", "Not an instance")
        dialog.get_by_id("resource-target-status", name="No matching instances.").wait_until_visible()
        submit.expect_disabled()
        set_filter(ui, search, "Not an instance", "WoolSource")
        source.click()
        source.expect_checked()
        imported()
        send("Canopy.jar")
        ready()
        choose()
        refused("The destination already contains content with this name.")
        for name, kind, folder in (("Forest.zip", "world save", "saves"), ("Aspen.zip", "resource pack", "resourcepacks"),
                                   ("Shade.zip", "shader pack", "shaderpacks"), ("Legacy.zip", "texture pack", "texturepacks"),
                                   ("Spruce.zip", "data pack", "datapacks")):
            send(name)
            ready(kind, name)
            if kind == "texture pack":
                show.click()
                show.expect_checked()
            if kind == "data pack":
                set_filter(ui, search, "", "WoolSource")
                dialog.get_by_id("resource-target-status", name="No available instances for this resource.").wait_until_visible()
                source.expect_disabled()
                submit.expect_disabled()
                cancel.click()
                continue
            choose()
            imported()
            if kind == "world save":
                guest_check(ui, base + "cmp -s saves/Forest/level.dat saves/Draft/level.dat", "World import changed level data")
            else:
                guest_check(ui, base + f"cmp -s Incoming/{name} {folder}/{name}", "Pack import changed the archive")
        ui.stop(app, menu=False)
        guest_check(ui, base + """test ! -e datapacks/Spruce.zip
            printf '\nGlobalDataPacksEnabled=true\n' >> ../instance.cfg
        """, "Unavailable data pack target was written")
        ui.launch(app)
        ax.get_by_id("instance/WoolSource").wait_until_visible(45)
        send("Spruce.zip")
        ready("data pack", "Spruce.zip")
        choose()
        imported()
        ui.stop(app, menu=False)
        guest_check(ui, base + r'''
            test -f mods/Canopy.jar && test ! -L mods/Canopy.jar
            cmp -s Incoming/Canopy.jar mods/Canopy.jar
            test "$(stat -f %i Incoming/Canopy.jar)" != "$(stat -f %i mods/Canopy.jar)"
            test ! -e ../../Seed/.minecraft/mods/Canopy.jar
            cmp -s Incoming/Spruce.zip datapacks/Spruce.zip
        ''', "The resource was not independently installed only into the chosen instance")
