# SPDX-License-Identifier: GPL-3.0-only
from .online_resource_common import (
    content_fixture, exact_file, expect_absent, install, latest, open_section, select_project,
)
from .world_refresh import guest_check


def exercise(ui, app):
    with content_fixture(ui, app, "download_world_data_packs", game="1.21.1", world=True) as base:
        version = latest(ui, "afk-display", "1.21.1", "datapack")
        ax = open_section(ui, app, "Data Packs", world=True)
        target = ax.get_by_id("download-world-target", name="World · QA Canopy")
        target.wait_until_visible()
        if "id" not in target.inspect() or "AXPress" in target.inspect():
            raise AssertionError("Expected a read-only world status")
        print("World QA target", flush=True)
        select_project(ui, ax, "AFK Display", version)
        print("World QA selected", flush=True)
        stale = ax.get_by_id("download-status", name=f"Could not install {version['file']}. The content folder must be a regular directory inside the instance.")
        guest_check(ui, base + "mv saves/Canopy ../held-world", "Could not move the selected synthetic save")
        install(ax, version)
        ax.get_by_id("modrinth-install/" + version["id"]).wait_until_actionable(90)
        stale.wait_until_visible(45)
        guest_check(ui, base + "test ! -e saves/Canopy && cp -R saves/Reserve saves/Canopy", "A missing world was recreated")
        print("World QA missing refused", flush=True)
        install(ax, version)
        ax.get_by_id("modrinth-install/" + version["id"]).wait_until_actionable(90)
        stale.wait_until_visible(45)
        guest_check(ui, base + """
            diff -rq saves/Canopy ../original-saves/Reserve >/dev/null
            mv saves/Canopy ../replacement
            mv ../held-world saves/Canopy
        """, "A replacement world was changed")
        print("World QA replacement refused", flush=True)
        guest_check(ui, base + "ln -s ../Reserve saves/Canopy/datapacks",
                    "Could not prepare a linked destination inside the synthetic fixture")
        install(ax, version)
        ax.get_by_id("modrinth-install/" + version["id"]).wait_until_actionable(90)
        ax.get_by_id("download-status", name=f"Could not install {version['file']}. The content folder must be a regular directory inside the instance.").wait_until_visible(90)
        print("World QA link refused", flush=True)
        expect_absent(ui, base, "saves/Reserve", version)
        guest_check(ui, base + "test -L saves/Canopy/datapacks && rm -- saves/Canopy/datapacks",
                    "The rejected install changed the linked path")
        install(ax, version)
        ax.get_by_id("download-status", name=f"Installed {version['file']}.").wait_until_visible(90)
        print("World QA installed", flush=True)
        target.wait_until_visible()
        ax.get_by_id("editor-nav-Worlds").click()
        ax.get_by_id("editor-nav-Worlds", name="Worlds, selected").wait_until_visible()
        ax.get_by_id("editor-nav-Data Packs").click()
        ax.get_by_id("instance-content-browse-downloads").click()
        ax.get_by_id("download-search").wait_until_actionable(45)
        target.expect_absent()
        print("World QA global", flush=True)
        ui.stop(app, menu=False)
        exact_file(ui, base, "saves/Canopy/datapacks", version)
        expect_absent(ui, base, "saves/Reserve/datapacks", version)
        expect_absent(ui, base, "datapacks", version)
        guest_check(ui, base + '''
            test "$(cat datapacks/probe)" = synthetic-global
            cmp -s saves/Canopy/level.dat ../original-saves/Canopy/level.dat
            diff -rq saves/Reserve ../original-saves/Reserve >/dev/null
        ''', "Downloading to the selected world changed neighboring fixture files")

        ax = open_section(ui, app, "Data Packs", world=True, browse=False)
        ax.get_by_id("data-pack-row/0", name=version["file"]).wait_until_visible()
        ax.get_by_id("resource-count", name="1 installed and enabled").wait_until_visible()
        ui.stop(app, menu=False)
        guest_check(ui, base + "cmp -s ../mmc-pack.json ../original-profile.json", "The world download changed the instance profile")
