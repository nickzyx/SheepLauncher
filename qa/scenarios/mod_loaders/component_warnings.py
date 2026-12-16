# SPDX-License-Identifier: GPL-3.0-only
"""Inspect existing warning and error details on a tagged instance."""
from ..accounts.instance_profile import select_instance
from ..instance_management.copy import fixture


def component_warnings(ui, app):
    with fixture(ui, app, "component-warnings", unique=True) as root:
        ui.shell(root + r'''
            cd WoolSource
            test -f "$tag"
            mkdir patches
            cat > mmc-pack.json <<'JSON'
{"formatVersion":1,"components":[
{"uid":"net.minecraft","version":"1.20.1","important":true,"cachedName":"Minecraft"},
{"uid":"qa.healthy","version":"1.0","cachedName":"Healthy Patch"},
{"uid":"qa.warning","version":"1.0","cachedName":"Warning Patch"},
{"uid":"qa.error","version":"1.0","cachedName":"Error Patch","disabled":true},
{"uid":"qa.broken","version":"1.0","cachedName":"Broken Patch","disabled":true},
{"uid":"qa.uncached","version":"1.0","cachedName":"Absent Patch","disabled":true}]}
JSON
            cat > patches/qa.healthy.json <<'JSON'
{"formatVersion":1,"uid":"qa.healthy","name":"Healthy Patch","version":"1.0"}
JSON
            cat > patches/qa.warning.json <<'JSON'
{"formatVersion":1,"uid":"qa.warning","name":"Warning Patch","version":"1.0","libraries":[],"+libraries":[]}
JSON
            cat > patches/qa.error.json <<'JSON'
{"formatVersion":1,"uid":"qa.error","name":"Error Patch","version":"1.0","tweakers":[],"-libraries":[]}
JSON
            printf '%s' '{' > patches/qa.broken.json
            shasum -a 256 mmc-pack.json patches/*.json > original
        ''')
        ax = select_instance(ui, app)
        ax.get_by_id("sidebar-overview").click()
        ax.get_by_id("editor-nav-Version", name="Version").click()
        details = "instance-version-component-problems"
        first = "instance-version-component-problem/0"
        second = "instance-version-component-problem/1"
        healthy = ax.get_by_id("instance-version-component/qa.healthy")
        healthy.click()
        healthy.expect_selected()
        ax.get_by_id(details).expect_absent()

        warning = ax.get_by_id("instance-version-component/qa.warning")
        print("Component healthy selection verified.", flush=True)
        warning.click()
        warning.expect_selected()
        ax.get_by_id("instance-version-component/qa.warning", name="Warning").wait_until_visible()
        warning_panel = ax.get_by_id(details, name="Issues with Warning Patch")
        warning_panel.wait_until_visible()
        if "AXGroup" not in warning_panel.inspect():
            raise AssertionError("The warning detail region has an unexpected accessibility role.")
        ax.within(details).get_by_id(
            first, name="Warning: Version file has both '+libraries' and 'libraries'. This is no longer supported."
        ).wait_until_visible()
        ax.within(details).get_by_id(second).expect_absent()

        error = ax.get_by_id("instance-version-component/qa.error", name="Error Patch, qa.error, 1.0, Disabled")
        print("Component warning verified.", flush=True)
        error.click()
        error.expect_selected()
        ax.get_by_id("instance-version-component/qa.error", name="Error").wait_until_visible()
        ax.get_by_id(details, name="Issues with Error Patch").wait_until_visible()
        for key, element in ((first, "tweakers"), (second, "-libraries")):
            issue = ax.within(details).get_by_id(
                key, name=f"Error: Version file contains unsupported element '{element}'"
            )
            issue.wait_until_visible()
            if "AXStaticText" not in issue.inspect():
                raise AssertionError("The component detail has an unexpected accessibility role.")

        print("Component ordered error descriptions verified.", flush=True)
        filter_field = ax.get_by_id("instance-version-component-search")
        filter_field.fill("healthy")
        ax.get_by_id(details).expect_absent()
        filter_field.fill("")
        error.expect_selected()
        ax.get_by_id(details, name="Issues with Error Patch").wait_until_visible()
        healthy.click()
        ax.get_by_id(details).expect_absent()
        print("Component filtering and selection recovery verified.", flush=True)
        broken = ax.get_by_id("instance-version-component/qa.broken")
        broken.click()
        broken.expect_selected()
        ax.within(details).get_by_id(first, name="Error: Could not read component metadata.").wait_until_visible()
        print("Component malformed metadata verified.", flush=True)
        filter_field.fill("uncached")
        unavailable = ax.get_by_id("instance-version-component/qa.uncached")
        unavailable.click()
        unavailable.expect_selected()
        ax.get_by_id(details, name="Issues with Absent Patch").wait_until_visible()
        ax.within(details).get_by_id(first, name="Error: Patch is not loaded yet.").wait_until_visible()
        print("Component missing metadata verified.", flush=True)
        ui.stop(app, menu=False)
        ui.shell(root + '''
            cd WoolSource
            shasum -a 256 -c original >/dev/null
        ''')
