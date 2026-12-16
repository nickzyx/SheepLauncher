# SPDX-License-Identifier: GPL-3.0-only
"""Reload a synthetic component profile while the Version page remains open."""
from ax import AXError
from ..accounts.instance_profile import select_instance
from ..instance_management.copy import fixture


def reload_components(ui, app):
    with fixture(ui, app, "reload-components", unique=True) as root:
        source = root + '''
            cd WoolSource
            test -f "$tag"
        '''

        def write_profile(version, warned=False):
            libraries = ',"libraries":[],"+libraries":[]' if warned else ""
            ui.shell(source + f'''
                mkdir -p patches
                cat > mmc-pack.next <<'JSON'
{{"formatVersion":1,"components":[
{{"uid":"net.minecraft","version":"1.20.1","important":true,"cachedName":"Minecraft"}},
{{"uid":"qa.reload","version":"{version}","cachedName":"Reload Patch","disabled":true}}]}}
JSON
                cat > patches/qa.reload.next <<'JSON'
{{"formatVersion":1,"uid":"qa.reload","name":"Reload Patch","version":"{version}"{libraries}}}
JSON
                mv -- patches/qa.reload.next patches/qa.reload.json
                mv -- mmc-pack.next mmc-pack.json
            ''')

        write_profile("1.0")
        ax = select_instance(ui, app)
        ax.get_by_id("sidebar-overview").click()
        ax.get_by_id("editor-nav-Version", name="Version").click()
        reload_button = ax.get_by_id("instance-version-reload", name="Reload Components")
        reload_button.wait_until_actionable()
        if not {"AXButton", "AXPress"}.issubset(reload_button.inspect()):
            raise AssertionError("Reload Components is missing its button action.")
        status = "instance-version-reload-status"
        row = "instance-version-component/qa.reload"
        field = ax.get_by_id("instance-version-component-search")
        field.fill("qa.reload")
        ax.get_by_id(row, name="Reload Patch, qa.reload, 1.0, Disabled").click()
        warning = ax.get_by_id("instance-version-component-problems", name="Issues with Reload Patch")
        warning.expect_absent()

        write_profile("2.0", warned=True)
        reload_button.click()
        try:
            reload_button.run("actionable", timeout=0)
        except AXError as exc:
            if exc.reason != "disabled":
                raise
            print("Reload disabled during update.", flush=True)
            try:
                ax.get_by_id(status, name="Reloading components…").wait_until_visible(0)
                print("Reload in-progress status visible.", flush=True)
            except AXError as exc:
                if exc.reason != "missing":
                    raise
        updated = ax.get_by_id(row, name="Reload Patch, qa.reload, 2.0, Disabled")
        updated.wait_until_visible(90)
        ax.get_by_id(status, name="Components reloaded.").wait_until_visible(90)
        if "AXGroup" not in ax.get_by_id(status).inspect():
            raise AssertionError("Reload result must expose a status.")
        updated.expect_selected()
        warning.wait_until_visible()
        print("Reload external change and warning verified.", flush=True)
        field.run("value", value="qa.reload")

        ui.shell(source + '''
            printf '%s' '{invalid' > invalid.json
            cp invalid.json mmc-pack.next
            mv -- mmc-pack.next mmc-pack.json
        ''')
        reload_button.wait_until_actionable()
        reload_button.click()
        ax.get_by_id(status, name="Could not reload the instance’s component profile.").wait_until_visible()
        updated.expect_selected()
        warning.wait_until_visible()
        if "AXGroup" not in ax.get_by_id(status).inspect():
            raise AssertionError("The failed reload must expose an alert.")
        ui.shell(source + "cmp -s invalid.json mmc-pack.json")
        print("Reload malformed profile preserved.", flush=True)

        # Force synchronous resolution: every component is a local override.
        # The incompatible equalities fail before a shared dependency can load.
        ui.shell(source + r'''
            cat > patches/net.minecraft.json <<'JSON'
{"formatVersion":1,"uid":"net.minecraft","name":"Minecraft","version":"1.20.1"}
JSON
            cat > patches/qa.reload.json <<'JSON'
{"formatVersion":1,"uid":"qa.reload","name":"Reload Patch","version":"2.5","requires":[{"uid":"qa.shared","equals":"1"}]}
JSON
            cat > patches/qa.other.json <<'JSON'
{"formatVersion":1,"uid":"qa.other","name":"Other Patch","version":"1","requires":[{"uid":"qa.shared","equals":"2"}]}
JSON
            cat > mmc-pack.next <<'JSON'
{"formatVersion":1,"components":[
{"uid":"net.minecraft","version":"1.20.1","important":true,"cachedName":"Minecraft"},
{"uid":"qa.reload","version":"2.5","cachedName":"Reload Patch","disabled":true},
{"uid":"qa.other","version":"1","cachedName":"Other Patch"}]}
JSON
            mv -- mmc-pack.next mmc-pack.json
        ''')
        reload_button.click()
        conflict = ax.get_by_id(status, name="Could not resolve the reloaded components. "
                                            "Conflicting requirements detected during dependency checking!")
        conflict.wait_until_visible(20)
        ax.get_by_id(status, name="Components reloaded.").expect_absent()
        ax.get_by_id(row, name="Reload Patch, qa.reload, 2.5, Disabled").expect_selected()
        reload_button.wait_until_actionable()
        print("Reload synchronous resolution failure verified.", flush=True)
        ui.shell(source + "mv patches/qa.other.json other-patch.json")
        write_profile("3.0")
        reload_button.click()
        restored = ax.get_by_id(row, name="Reload Patch, qa.reload, 3.0, Disabled")
        try:
            restored.wait_until_visible(20)
            print("Reload repaired row visible.", flush=True)
            ax.get_by_id(status, name="Components reloaded.").wait_until_visible(20)
        except AXError:
            state = ui.shell(source + r'''
                i=0
                while uid=$(plutil -extract components.$i.uid raw -o - mmc-pack.json 2>/dev/null); do
                    if [[ "$uid" == qa.reload ]]; then break; fi
                    i=$((i+1))
                done
                if [[ "$uid" == qa.reload && "$(plutil -extract components.$i.version raw -o - mmc-pack.json)" == 3.0 ]]; then echo repaired; fi
            ''')
            print("Reload repaired version on disk:", state == "repaired", flush=True)
            for phase, locator in (("conflict", conflict), ("success", ax.get_by_id(status, name="Components reloaded."))):
                try:
                    locator.wait_until_visible(0)
                    print("Reload last status", phase, flush=True)
                except AXError:
                    pass
            raise
        restored.expect_selected()
        warning.expect_absent()
        field.run("value", value="qa.reload")
        print("Reload restored profile verified.", flush=True)
        ui.stop(app, menu=False)
        ui.shell(source + '''
            i=0
            while uid=$(plutil -extract components.$i.uid raw -o - mmc-pack.json 2>/dev/null); do
                if [[ "$uid" == qa.reload ]]; then break; fi
                i=$((i+1))
            done
            test "$uid" = qa.reload
            test "$(plutil -extract components.$i.version raw -o - mmc-pack.json)" = 3.0
            test "$(plutil -extract version raw -o - patches/qa.reload.json)" = 3.0
        ''')
