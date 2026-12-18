# SPDX-License-Identifier: GPL-3.0-only
from .online_resource_common import content_fixture, latest, open_section, search
from .world_refresh import guest_check


def exercise(ui, app):
    with content_fixture(ui, app, "loader_search_override") as base:
        guest_check(ui, base + r"""
            printf '\nOverrideModDownloadLoaders=true\nModDownloadLoaders=[\\"Fabric\\"]\n' >> ../instance.cfg
        """, "Could not set a synthetic Fabric search override")
        ax = open_section(ui, app, "Mods")
        ax.get_by_id("download-missing-loader", name="A compatible mod loader is required").wait_until_visible(35)
        ax.get_by_id("download-cancel-loader").click()
        guest_check(ui, base + "cmp -s ../mmc-pack.json ../original-profile.json", "Search override changed a vanilla instance")
        print("Loader QA vanilla with override", flush=True)
    with content_fixture(ui, app, "resource_install_loader_prompt") as base:
        version = latest(ui, "sodium", loader="fabric")
        ax = open_section(ui, app, "Mods")
        prompt = ax.get_by_id("download-missing-loader", name="A compatible mod loader is required")
        prompt.wait_until_visible(35)
        choose = ax.get_by_id("download-install-loader", name="Go to Version")
        cancel = ax.get_by_id("download-cancel-loader", name="Cancel")
        for control in (choose, cancel):
            if not {"id", "AXButton", "AXPress"}.issubset(control.inspect()):
                raise AssertionError("Missing accessible loader choice")
        ax.get_by_id("download-search").expect_absent()
        print("Loader QA prompt", flush=True)
        ax.get_by_id("download-cancel-loader").click()
        guest_check(ui, base + "cmp -s ../mmc-pack.json ../original-profile.json",
                    "Canceling the missing-loader prompt changed the tagged profile")
        ax.get_by_id("instance-content-browse-downloads").click()
        choose.click(35)
        ax.get_by_id("instance-version-component/net.minecraft").wait_until_visible(25)
        ax.get_by_id("install-component-loader").click()
        fabric = ax.get_by_id("instance-loader-choice/net.fabricmc.fabric-loader")
        fabric.click(45)
        fabric.expect_selected()
        ax.get_by_id("instance-version-catalog").wait_until_visible(45)
        ax.get_by_id("history-back", name="Back").click(45)
        ax.get_by_id("instance-version-catalog").expect_absent()
        ax.get_by_id("editor-nav-Mods").click()
        ax.get_by_id("instance-content-browse-downloads").click()
        prompt.wait_until_visible(35)
        guest_check(ui, base + "cmp -s ../mmc-pack.json ../original-profile.json", "Loader catalog Back wrote a component")
        print("Loader QA canceled", flush=True)
        choose.click(35)
        ax.get_by_id("instance-version-component/net.minecraft").wait_until_visible(25)
        ax.get_by_id("install-component-loader").click()
        fabric = ax.get_by_id("instance-loader-choice/net.fabricmc.fabric-loader")
        fabric.click(45)
        fabric.expect_selected()
        print("Selected Fabric from the loader row.", flush=True)
        ax.get_by_id("instance-version-catalog").wait_until_visible(30)
        ax.get_by_id("apply-component-version", name="Install").click(45)
        print("Loader QA installing", flush=True)
        search(ui, ax, "Sodium")
        ax.get_by_id(f"modrinth-versions/{version['project']}").wait_until_visible(45)
        ui.stop(app, menu=False)
        guest_check(ui, base + '''
            /usr/bin/plutil -extract components json -o - ../mmc-pack.json | /usr/bin/grep -q net.fabricmc.fabric-loader
            test "$(cat mods/check)" = original
        ''', "The selected loader did not persist in the tagged instance profile")

        print("Loader QA persisted", flush=True)
        ax = open_section(ui, app, "Mods")
        ax.get_by_id("download-search").wait_until_actionable(45)
        ax.get_by_id("download-missing-loader").expect_absent()
        ui.stop(app, menu=False)
        guest_check(ui, base + r"""
            printf '\nOverrideModDownloadLoaders=true\nModDownloadLoaders=[]\n' >> ../instance.cfg
            cp ../mmc-pack.json ../after-loader.json
        """, "Could not set a disposable empty loader override")
        ax = open_section(ui, app, "Mods")
        ax.get_by_id("download-status", name="Select a supported mod loader before browsing Modrinth mods.").wait_until_visible(35)
        ax.get_by_id("download-missing-loader").expect_absent()
        ui.stop(app, menu=False)
        guest_check(ui, base + "cmp -s ../mmc-pack.json ../after-loader.json", "Unsupported loader override changed the installed loader")
