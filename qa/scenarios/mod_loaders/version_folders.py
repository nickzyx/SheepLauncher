# SPDX-License-Identifier: GPL-3.0-only
"""Verify Finder destinations from the Version page on a tagged guest instance."""
import subprocess
import time

from ..accounts.instance_profile import select_instance
from ..instance_management.copy import fixture


def folder_button(ui, app, key, label):
    ax = select_instance(ui, app)
    ax.get_by_id("sidebar-overview").click()
    ax.get_by_id("editor-nav-Version", name="Version").click()
    button = ax.get_by_id(f"instance-version-{key}-folder", name=label)
    button.wait_until_actionable()
    if not {"AXButton", "AXPress"}.issubset(button.inspect()):
        raise AssertionError("Version folder control lacks a button press action.")
    return ax, button


def verify_destination(ui, root, directory):
    deadline = time.monotonic() + 15
    while ui.shell('''osascript -l JavaScript -e '
        ObjC.import("AppKit");
        ObjC.unwrap($.NSWorkspace.sharedWorkspace.frontmostApplication.bundleIdentifier)
            === "com.apple.finder" ? "finder" : "other"' ''') != "finder":
        if time.monotonic() >= deadline:
            raise AssertionError("Opening the folder did not activate Finder.")
        time.sleep(.25)

    # Verify the actual displayed directory, not just a matching title.
    # Only the exact tagged target gets this visible marker. Finder must
    # reflect both the insertion and removal without clipboard access.
    marker = {"minecraft": "Canopy Meadow", ".minecraft": "Maple Orchard", "libraries": "Willow Library"}[directory]
    try:
        ui.shell(root + f"""
            test -f "WoolSource/$tag" && test -d "WoolSource/{directory}" && test ! -L "WoolSource/{directory}"
            mkdir "WoolSource/{directory}/{marker}"
        """)
    except subprocess.CalledProcessError:
        raise AssertionError("Opening the folder did not create the expected directory.") from None
    ui.wait(marker, timeout=18)
    ui.shell(root + f'test -f "WoolSource/$tag" && rmdir "WoolSource/{directory}/{marker}"')
    ui.wait_gone(marker)
    print("Finder destination verified using a tagged directory marker.", flush=True)
    ui.key("meta-w")


def open_minecraft_folder(ui, app):
    with fixture(ui, app, "version-minecraft-folder", unique=True) as root:
        ui.shell(root + r'''
            cd WoolSource
            test -f "$tag" && test ! -e minecraft && test ! -L minecraft
            mv -- .minecraft fixture-content
            cp mmc-pack.json original.json
        ''')
        _, button = folder_button(ui, app, "minecraft", "Open Minecraft Folder")
        button.click()
        verify_destination(ui, root, "minecraft")
        ui.stop(app, menu=False)
        ui.shell(root + r'''
            cd WoolSource
            cmp -s mmc-pack.json original.json
            test -f fixture-content/options.txt
            mv minecraft created-folder
            mv fixture-content .minecraft
        ''')
        _, button = folder_button(ui, app, "minecraft", "Open Minecraft Folder")
        button.click()
        verify_destination(ui, root, ".minecraft")
        ui.stop(app, menu=False)
        ui.shell(root + '''
            cd WoolSource
            test -f .minecraft/options.txt && test ! -e minecraft
            cmp -s mmc-pack.json original.json
        ''')


def open_libraries_folder(ui, app):
    with fixture(ui, app, "version-libraries-folder", unique=True) as root:
        ui.shell(root + r'''
            cd WoolSource
            test -f "$tag" && test ! -e libraries && test ! -L libraries
            cp mmc-pack.json original.json
        ''')
        _, button = folder_button(ui, app, "libraries", "Open Local Libraries")
        button.click()
        verify_destination(ui, root, "libraries")
        ui.stop(app, menu=False)
        ui.shell(root + r'''
            test -f "WoolSource/$tag" && test -d WoolSource/libraries
            test ! -e wooltwin && test ! -L wooltwin
            mkdir wooltwin
            touch "wooltwin/$tag"
            mv -- WoolSource/libraries WoolSource/libraries-original
            ln -s ../wooltwin WoolSource/libraries
        ''')
        ax, button = folder_button(ui, app, "libraries", "Open Local Libraries")
        button.click()
        error = ax.get_by_id(
            "instance-version-folder-error",
            name="The selected folder is a link or is outside this instance.",
        )
        error.wait_until_visible()
        if "AXGroup" not in error.inspect():
            raise AssertionError("Expected a linked-folder alert.")
        print("Finder linked libraries refusal verified.", flush=True)
        button.wait_until_actionable()
        ui.shell(root + r'''
            test "$(readlink WoolSource/libraries)" = ../wooltwin
            test -f "wooltwin/$tag"
            cmp -s WoolSource/mmc-pack.json WoolSource/original.json
        ''')
        ui.shell(root + r'''
            test -f "WoolSource/$tag" && test "$(readlink WoolSource/libraries)" = ../wooltwin
            unlink WoolSource/libraries
            mv WoolSource/libraries-original WoolSource/libraries
        ''')
        button.click()
        verify_destination(ui, root, "libraries")
        error.expect_absent()
        ui.stop(app, menu=False)
        ui.shell(root + "cmp -s WoolSource/mmc-pack.json WoolSource/original.json")
