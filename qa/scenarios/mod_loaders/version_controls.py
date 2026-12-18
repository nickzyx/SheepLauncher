# SPDX-License-Identifier: GPL-3.0-only
"""Check keyboard reorder and same-version loader reinstall in Version."""
import shlex

from ax import AXError

from ..accounts.instance_profile import select_instance
from ..accounts.order import option_move
from ..instance_management.copy import fixture


def _version_page(ui, app):
    ax = select_instance(ui, app)
    ax.get_by_id("sidebar-overview").click()
    ax.get_by_id("editor-nav-Version", name="Version").click()
    ax.get_by_id("instance-version-reload", name="Refresh").wait_until_actionable(45)
    return ax


_FIND_LOADER = r"""
    loader_index=0
    while found=$(plutil -extract components.$loader_index.uid raw -o - mmc-pack.json 2>/dev/null); do
        if [[ "$found" == "$loader_uid" ]]; then break; fi
        loader_index=$((loader_index + 1))
    done
    test "${found:-}" = "$loader_uid"
"""


def _loader_fields(source, uid):
    return source + f"loader_uid={shlex.quote(uid)}\n" + _FIND_LOADER


def move_component_down(ui, app):
    with fixture(ui, app, "keyboard-reorder", unique=True) as root:
        source = root + """
            cd WoolSource
            test -f "$tag"
        """
        ui.shell(source + """
            mkdir patches
            cat > mmc-pack.json <<'JSON'
{"formatVersion":1,"components":[
{"uid":"net.minecraft","version":"1.20.1","important":true,"cachedName":"Minecraft"},
{"uid":"qa.first","version":"1.0","cachedName":"First"},
{"uid":"qa.second","version":"1.0","cachedName":"Second"}
]}
JSON
            printf '%s\n' '{"formatVersion":1,"uid":"qa.first","name":"First","version":"1.0"}' > patches/qa.first.json
            printf '%s\n' '{"formatVersion":1,"uid":"qa.second","name":"Second","version":"1.0"}' > patches/qa.second.json
        """)
        ax = _version_page(ui, app)
        row = ax.get_by_id("instance-version-component/qa.first")
        row.click()
        row.expect_selected()
        for key, order in (("down", ("qa.second", "qa.first")),
                           ("up", ("qa.first", "qa.second"))):
            option_move(ui, key)
            ax.get_by_id("instance-version-reload", name="Refresh").wait_until_actionable(45)
            row.expect_selected()
            saved_order = ui.shell(source + r"""
                row=0
                while uid=$(plutil -extract components.$row.uid raw -o - mmc-pack.json 2>/dev/null); do
                    case "$uid" in qa.first|qa.second) printf '%s\n' "$uid";; esac
                    row=$((row + 1))
                done
            """).splitlines()
            if tuple(saved_order) != order:
                raise AssertionError(f"Option+{key} saved {saved_order!r}; expected {order!r}.")


def reinstall_disabled_loader(ui, app):
    uid = "net.fabricmc.fabric-loader"
    version = "0.16.14"
    with fixture(ui, app, "reinstall-disabled-loader", unique=True) as root:
        source = root + """
            cd WoolSource
            test -f "$tag"
        """
        ui.shell(source + f"""
            cat > mmc-pack.json <<'JSON'
{{"formatVersion":1,"components":[
{{"uid":"net.minecraft","version":"1.20.1","important":true,"cachedName":"Minecraft"}},
{{"uid":"{uid}","version":"{version}","cachedName":"Fabric Loader","disabled":true}}
]}}
JSON
        """)
        ax = _version_page(ui, app)
        row = f"instance-version-component/{uid}"
        ax.get_by_id(row, name=f"Fabric Loader, {uid}, {version}, Disabled").wait_until_visible()
        ax.get_by_id(f"instance-version-component-actions/{uid}").click()
        ax.get_by_role("AXMenuItem", name="Change Version…").click()
        ax.get_by_id(f"instance-loader-choice/{uid}").expect_selected()
        ax.get_by_id("instance-version-catalog-search").fill(version)
        ax.get_by_id(f"instance-version-catalog-choice/{version}").expect_selected()
        ax.get_by_id("apply-component-version", name="Enable").click(45)
        enabled = ax.get_by_id(row, name=f"Fabric Loader, {uid}, {version}, Enabled")
        enabled.wait_until_visible(90)
        enabled.expect_selected()
        ui.stop(app, menu=False)
        ui.shell(_loader_fields(source, uid) + f"""
            test "$(plutil -extract components.$loader_index.version raw -o - mmc-pack.json)" = {shlex.quote(version)}
            if disabled=$(plutil -extract components.$loader_index.disabled raw -o - mmc-pack.json 2>/dev/null); then
                test "$disabled" = false
            fi
        """)


def install_loader(ui, app, uid, minecraft, *, change_version=False):
    with fixture(ui, app, "loader-accessibility", unique=True) as root:
        source = root + """
            cd WoolSource
            test -f "$tag"
        """
        ui.shell(source + f"""
            printf '%s\n' '{{"formatVersion":1,"components":[{{"uid":"net.minecraft","version":"{minecraft}","important":true}}]}}' > mmc-pack.json
        """)
        ax = _version_page(ui, app)
        ax.get_by_id("install-component-loader").click()
        loader = ax.get_by_id(f"instance-loader-choice/{uid}")
        loader.wait_until_visible(45)
        try:
            loader.run("selected", timeout=0)
        except AXError as error:
            if error.reason != "unselected":
                raise
            loader.click(45)
        loader.expect_selected()
        ax.get_by_id("apply-component-version", name="Install").click(60)
        row = f"instance-version-component/{uid}"
        ax.get_by_id(row).wait_until_visible(90)
        ax.get_by_id(row).expect_selected()
        original = ui.shell(_loader_fields(source, uid) + """
            plutil -extract components.$loader_index.version raw -o - mmc-pack.json
        """).strip()
        if change_version:
            replacement = "0.16.14" if original != "0.16.14" else "0.15.11"
            ax.get_by_id(f"instance-version-component-actions/{uid}").click()
            ax.get_by_role("AXMenuItem", name="Change Version…").click()
            loader.expect_selected()
            ax.get_by_id("instance-version-catalog-search").fill(replacement)
            ax.get_by_id(f"instance-version-catalog-choice/{replacement}").click(45)
            ax.get_by_id("apply-component-version", name="Install").click(45)
            ax.get_by_id(row).wait_until_visible(90)
            ax.get_by_id(row).expect_selected()
            original = replacement
        ui.stop(app, menu=False)
        ui.shell(_loader_fields(source, uid) + f"""
            test "$(plutil -extract components.$loader_index.version raw -o - mmc-pack.json)" = {shlex.quote(original)}
        """)
