# SPDX-License-Identifier: GPL-3.0-only
from .world_refresh import guest_check
from .online_resource_common import (
    LEGACY, content_fixture, exact_file, expect_absent, install, latest, open_section, select_project,
)


def exercise(ui, app):
    with content_fixture(ui, app, "modern_texture_guard") as base:
        ax = open_section(ui, app, "Texture Packs")
        ax.get_by_id("download-status", name="Use Resource Packs for this Minecraft version.").wait_until_visible(30)
        guest_check(ui, base + 'test -z "$(ls -A texturepacks)"', "Modern texture refusal wrote a pack")
        print("Texture QA modern guard", flush=True)
    with content_fixture(ui, app, "download_texture_packs", game=LEGACY) as base:
        version = latest(ui, "prominence-of-minecraft", LEGACY)
        print("Texture QA resolved", flush=True)
        ax = open_section(ui, app, "Texture Packs", browse=False)
        browse = ax.get_by_id("instance-content-browse-downloads", name="Download…")
        browse.wait_until_actionable()
        if not {"AXButton", "id", "AXPress"}.issubset(browse.inspect()):
            raise AssertionError("Missing texture download AX button")
        browse.click()
        print("Texture QA browse", flush=True)
        select_project(ui, ax, "Prominence Of Minecraft", version)
        print("Texture QA selected", flush=True)
        install_control = ax.get_by_id("modrinth-install/" + version["id"], name="Install")
        if not {"AXButton", "AXPress", "id"}.issubset(install_control.inspect()):
            raise AssertionError("Missing install AX button")
        install(ax, version)
        ax.get_by_id("download-status", name=f"Installed {version['file']}.").wait_until_visible(90)
        ui.stop(app, menu=False)
        exact_file(ui, base, "texturepacks", version)
        expect_absent(ui, base, "resourcepacks", version)

        print("Texture QA installed", flush=True)
        ax = open_section(ui, app, "Texture Packs", browse=False)
        ax.get_by_id("texture-pack-row/0", name=version["file"]).wait_until_visible(30)
        ax.get_by_id("editor-nav-Resource Packs").click()
        ax.get_by_id("instance-content-browse-downloads").click()
        ax.get_by_id("download-search", name="Search").wait_until_actionable(45)
        ui.stop(app, menu=False)
        guest_check(ui, base + "cmp -s ../mmc-pack.json ../original-profile.json", "Texture download modified the profile")
