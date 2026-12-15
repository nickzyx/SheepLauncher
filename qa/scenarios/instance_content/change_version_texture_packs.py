# SPDX-License-Identifier: GPL-3.0-only
import shlex

from .online_resource_common import (
    LEGACY, catalog, confirm_prompt, content_fixture, exact_file, install, open_section,
)
from .world_refresh import guest_check


def exercise(ui, app):
    with content_fixture(ui, app, "change_version_texture_packs", game=LEGACY) as base:
        versions = catalog(ui, "prominence-of-minecraft", LEGACY)
        if len(versions) < 2:
            raise AssertionError("The public texture pack fixture needs two compatible releases.")
        new, old = versions[0], versions[1]
        filename = old["file"] + ".disabled"
        file = shlex.quote("texturepacks/" + filename)
        url = shlex.quote(old["url"])
        guest_check(ui, base + f"/usr/bin/curl -fSs --max-time 12 {url} -o {file}",
                    "Could not seed the older public texture pack")
        exact_file(ui, base, "texturepacks", old, filename=filename)
        ax = open_section(ui, app, "Texture Packs", browse=False)
        ax.get_by_id("texture-pack-row/0").click(30)
        print("Texture QA select", flush=True)
        ax.get_by_id("texture-pack-row/0").expect_selected()
        control = ax.get_by_id("check-resource", name="Check Version…")
        control.wait_until_actionable()
        if not {"AXButton", "AXPress", "id"}.issubset(control.inspect()):
            raise AssertionError("Missing version check AX button")
        control.click()
        confirm_prompt(ui, ax, "Check Version")
        print("Texture QA identify", flush=True)
        home = ax.get_by_id("download-project-link/homepage", name="Modrinth Homepage")
        home.wait_until_actionable(30)
        ax.get_by_id("check-modrinth-versions").click(30)
        ax.get_by_id("modrinth-install/" + new["id"], name="Replace").wait_until_actionable(45)
        home.wait_until_actionable()
        ax.get_by_role("AXLink", name="Modrinth Homepage").wait_until_actionable()
        ax.get_by_id("download-description-toggle", name="Read Description").wait_until_actionable()
        print("Texture QA versions", flush=True)
        ax.get_by_id(f"modrinth-install/{old['id']}", name="Installed").expect_disabled()
        install(ax, new)
        confirm_prompt(ui, ax, "Cancel")
        exact_file(ui, base, "texturepacks", old, filename=filename)
        print("Texture QA canceled", flush=True)
        install(ax, new)
        ax.get_by_role("AXButton", name="Replace Version").wait_until_actionable(30)
        guest_check(ui, base + f"cp {file} ../original.zip && printf changed > {file}", "Cannot stage a stale selection")
        confirm_prompt(ui, ax, "Replace Version")
        ax.get_by_id("download-status", name="The selected file is unreadable or has changed. Check its version again.").wait_until_visible(60)
        guest_check(ui, base + f'test "$(cat {file})" = changed && test ! -e ../.sheep-resource-backups && cp ../original.zip {file}', "Stale replacement changed the fixture")
        print("Texture QA stale", flush=True)
        install(ax, new)
        confirm_prompt(ui, ax, "Replace Version")
        ax.get_by_id("download-status").wait_until_visible(90)
        ax.get_by_id("download-progress").expect_absent(90)
        ui.stop(app, menu=False)
        exact_file(ui, base, "texturepacks", new, filename=filename)
        original_hash = shlex.quote(old["sha512"])
        guest_check(ui, base + f'''
            set -- ../.sheep-resource-backups/*
            test "$#" -eq 1 && test -f "$1"
            test "$(/usr/bin/shasum -a 512 -- "$1" | cut -d " " -f1)" = {original_hash}
        ''', "Replacement did not preserve the original bytes in an instance backup")

        print("Texture QA replaced", flush=True)
        ax = open_section(ui, app, "Texture Packs", browse=False)
        ax.get_by_id("texture-pack-row/0", name=old["file"]).wait_until_visible()
        ax.get_by_id("resource-count", name="1 installed, 0 enabled").wait_until_visible()
        ui.stop(app, menu=False)
        guest_check(ui, base + "cmp -s ../mmc-pack.json ../original-profile.json", "Version change altered the profile")
