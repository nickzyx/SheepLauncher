# SPDX-License-Identifier: GPL-3.0-only
"""Check the profile-specific recommendation in both LWJGL version pickers."""
from ax import AXError
from ..accounts.instance_profile import select_instance
from ..instance_management.copy import fixture


def recommend_lwjgl(ui, app):
    contexts = (
        ("org.lwjgl", "1.12.2", "2.9.3", "2.9.3", "2.9.0"),
        ("org.lwjgl3", "1.20.1", "3.3.1", "", "3.3.2"),
        ("org.lwjgl3", "1.20.1", "3.3.1", "qa-missing-version", "3.3.2"),
        ("org.lwjgl3", "1.20.1", "3.3.1", "", ""),
    )
    for component, minecraft, installed, required, suggested in contexts:
        recommended = required or suggested
        requirement_uid = component if recommended else "qa.unrelated"
        with fixture(ui, app, "recommend-lwjgl", unique=True) as root:
            source = root + '''
                cd WoolSource
                test -f "$tag"
            '''
            ui.shell(source + f'''
                cat > mmc-pack.json <<'JSON'
{{"formatVersion":1,"components":[
{{"uid":"net.minecraft","version":"{minecraft}","important":true,"cachedName":"Minecraft","cachedRequires":[
{{"uid":"{requirement_uid}","equals":"{required}","suggests":"{suggested}"}}]}},
{{"uid":"{component}","version":"{installed}","cachedName":"LWJGL"}}]}}
JSON
                cp mmc-pack.json original.json
            ''')
            ax = select_instance(ui, app)
            ax.get_by_id("sidebar-overview").click()
            ax.get_by_id("editor-nav-Version", name="Version").click()
            ax.get_by_id(f"instance-version-component/{component}").click()
            change = ax.get_by_id("change-component-version", name="Change Version…")
            ax.get_by_id(f"instance-version-component/{component}").expect_selected()
            change.wait_until_actionable()
            if not {"AXButton", "id", "AXPress"}.issubset(change.inspect()):
                raise AssertionError("Expected an actionable Change Version control.")
            change.click()
            finish = ax.get_by_id("cancel-component-version", name="Back")
            refresh = ax.get_by_id("refresh-component-catalog", name="Refresh")
            try:
                finish.run("actionable", timeout=0)
            except AXError as exc:
                if exc.reason != "disabled":
                    raise
                print("LWJGL catalog disabled while loading.", flush=True)
            finish.wait_until_actionable(45)
            for action in (finish, refresh):
                if not {"AXButton", "id", "AXPress"}.issubset(action.inspect()):
                    raise AssertionError("Expected an identified catalog action.")
            catalog = ax.get_by_id("instance-version-catalog", name="Component versions")
            if "AXList" not in catalog.inspect():
                raise AssertionError("Expected a component list.")
            search = ax.get_by_id("instance-version-catalog-search", name="Search versions")
            if "AXTextField" not in search.inspect():
                raise AssertionError("Expected a version search field.")
            search.fill("qa-no-such-release")
            empty = ax.get_by_id("instance-version-catalog-status", name="No matching versions.")
            empty.wait_until_visible()
            apply = ax.get_by_id("apply-component-version", name="Change Version")
            apply.expect_disabled()
            if "AXGroup" not in empty.inspect():
                raise AssertionError("Expected a read-only no-results status.")
            search.fill(installed)
            row = "instance-version-catalog-choice/"
            ax.get_by_id(row + installed).expect_selected()
            apply.wait_until_actionable()
            if not {"AXButton", "id", "AXPress"}.issubset(apply.inspect()):
                raise AssertionError("Expected a working version Apply button.")
            print("LWJGL installed selection verified.", flush=True)
            if not recommended or recommended == "qa-missing-version":
                for version in ("3.3.1", "3.3.2"):
                    search.fill(version)
                    ax.get_by_id(row + version).wait_until_visible()
                    ax.get_by_id(row + version, name=f"{version}, Recommended for this Minecraft version").expect_absent()
                finish.click()
                ax.get_by_id(f"instance-version-component/{component}").expect_selected()
                ui.stop(app, menu=False)
                ui.shell(source + "cmp -s mmc-pack.json original.json")
                print("LWJGL absent recommendation verified.", flush=True)
                continue
            search.fill(recommended)
            option = ax.get_by_id(
                row + recommended, name=f"{recommended}, Recommended for this Minecraft version"
            )
            option.wait_until_actionable()
            option.click()
            option.expect_selected()
            if "AXStaticText" not in option.inspect():
                raise AssertionError("The recommended version has an unexpected accessibility role.")
            print("LWJGL recommendation selected.", flush=True)
            refresh.click()
            finish.wait_until_actionable(45)
            option.expect_selected()
            search.run("value", value=recommended)
            print("LWJGL refresh preserved choice.", flush=True)
            if required and required != suggested:
                search.fill(suggested)
                ax.get_by_id(row + suggested).wait_until_visible()
                apply.expect_disabled()
                ax.get_by_id(
                    row + suggested, name=f"{suggested}, Recommended for this Minecraft version"
                ).expect_absent()
            finish.click()
            ax.get_by_id(f"instance-version-component/{component}").expect_selected()
            ui.stop(app, menu=False)
            ui.shell(source + "cmp -s mmc-pack.json original.json")

            if component == "org.lwjgl3" and recommended == "3.3.2":
                # Repeat after checking Back preserved every byte. Choose the
                # suggestion, save it, then verify the disk and a cold picker.
                for saved in (False, True):
                    ax = select_instance(ui, app)
                    ax.get_by_id("sidebar-overview").click()
                    ax.get_by_id("editor-nav-Version", name="Version").click()
                    ax.get_by_id("instance-version-component/org.lwjgl3").click()
                    ax.get_by_id("change-component-version").click()
                    ax.get_by_id("cancel-component-version").wait_until_actionable(45)
                    ax.get_by_id("instance-version-catalog-search").fill(recommended)
                    pick = ax.get_by_id(row + recommended)
                    if saved:
                        pick.expect_selected()
                        ax.get_by_id("cancel-component-version").click()
                    else:
                        pick.click()
                        pick.expect_selected()
                        ax.get_by_id("apply-component-version").click()
                        ax.get_by_id("instance-version-component/org.lwjgl3").wait_until_visible(90)
                    ui.stop(app, menu=False)
                    ui.shell(source + r"""
                        i=0
                        while uid=$(plutil -extract components.$i.uid raw -o - mmc-pack.json 2>/dev/null); do
                            if [[ "$uid" == org.lwjgl3 ]]; then break; fi
                            i=$((i+1))
                        done
                        test "$uid" = org.lwjgl3
                        test "$(plutil -extract components.$i.version raw -o - mmc-pack.json)" = 3.3.2
                    """)
                print("LWJGL apply persisted after restart.", flush=True)
