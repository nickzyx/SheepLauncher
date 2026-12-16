# SPDX-License-Identifier: GPL-3.0-only
"""Check that reopening Version reads disk even after its profile was cached."""
from ..accounts.instance_profile import select_instance
from ..instance_management.copy import fixture
from ..instance_settings.command_variables import guest_check


def exercise(ui, app):
    with fixture(ui, app, "version_open", unique=True) as root:
        base = root + '''
            test ! -L WoolSource && test -f "WoolSource/$tag"
            cd WoolSource
        '''
        guest_check(ui, base + '''
            mkdir patches
            cat > patches/net.minecraft.json <<'JSON'
{"formatVersion":1,"uid":"net.minecraft","name":"Minecraft","version":"1.20.1"}
JSON
            cat > mmc-pack.json <<'JSON'
{"formatVersion":1,"components":[
{"uid":"net.minecraft","version":"1.20.1","important":true,"cachedName":"Minecraft"},
{"uid":"qa.cached","version":"1.0","cachedName":"Cached Component","disabled":true}]}
JSON
            cat > external.json <<'JSON'
{"formatVersion":1,"components":[
{"uid":"net.minecraft","version":"1.20.1","important":true,"cachedName":"Minecraft"},
{"uid":"qa.external","version":"2.0","cachedName":"External Component","disabled":true}]}
JSON
            printf '%s' '{invalid' > malformed.json
        ''', "Could not set up the disposable Version profile.")

        ax = select_instance(ui, app)
        edit = ax.get_by_id("sidebar-overview")
        edit.click()
        version_page = ax.get_by_id("editor-nav-Version", name="Version")
        minecraft_page = ax.get_by_id("editor-nav-Minecraft", name="Minecraft")
        cached = ax.get_by_id("instance-version-component/qa.cached",
                              name="Cached Component, qa.cached, 1.0, Disabled")
        external = ax.get_by_id("instance-version-component/qa.external",
                                name="External Component, qa.external, 2.0, Disabled")
        reload_button = ax.get_by_id("instance-version-reload", name="Reload Components")
        status = ax.get_by_id("instance-version-reload-status",
                              name="Could not reload the instance’s component profile.")
        version_page.click()
        cached.wait_until_visible(60)
        minecraft_page.click()
        cached.expect_absent()
        guest_check(ui, base + 'cp external.json mmc-pack.next && mv mmc-pack.next mmc-pack.json',
                    "Could not write the external component profile.")
        version_page.click()
        external.wait_until_visible(60)
        ax.get_by_id("instance-version-component/qa.cached").expect_absent()
        reload_button.wait_until_actionable()
        print("Reopening Version displayed the components written externally.", flush=True)

        minecraft_page.click()
        external.expect_absent()
        guest_check(ui, base + 'cp malformed.json mmc-pack.next && mv mmc-pack.next mmc-pack.json',
                    "Could not write the malformed profile fixture.")
        version_page.click()
        status.wait_until_visible(60)
        if "AXGroup" not in status.inspect():
            raise AssertionError("The failed implicit reload must expose an accessible alert.")
        ax.get_by_id("instance-version-component/qa.external").expect_absent()
        reload_button.wait_until_actionable()
        guest_check(ui, base + 'cmp -s malformed.json mmc-pack.json',
                    "Opening Version modified the malformed file.")

        print("Malformed open showed the error and left the file unchanged.", flush=True)
        # Explicit Reload resolves metadata, including disabled components.
        guest_check(ui, base + '''
            cat > patches/qa.external.json <<'JSON'
{"formatVersion":1,"uid":"qa.external","name":"External Component","version":"2.0"}
JSON
            cp external.json mmc-pack.next && mv mmc-pack.next mmc-pack.json
        ''', "Could not repair the disposable profile.")
        reload_button.click()
        external.wait_until_visible(60)
        print("Explicit Reload displayed the repaired external row.", flush=True)
        ax.get_by_id("instance-version-reload-status", name="Components reloaded.").wait_until_visible(60)
        status.expect_absent()
        ui.stop(app, menu=False)
        guest_check(ui, base + '''
            test "$(plutil -extract components.1.uid raw -o - mmc-pack.json)" = qa.external
            test "$(plutil -extract components.1.version raw -o - mmc-pack.json)" = 2.0
        ''', "The repaired external profile did not persist after Sheep quit.")
        print("Malformed open reported an error, and explicit Reload restored the repaired profile.", flush=True)
