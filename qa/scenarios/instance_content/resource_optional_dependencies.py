# SPDX-License-Identifier: GPL-3.0-only
import shlex
from ax import AXError
from .online_resource_common import (
    catalog, content_fixture, exact_file, expect_absent, install, open_section, select_project, public_json,
)
from .resource_dependencies import dependency_project
from .world_refresh import guest_check


def unchecked(item):
    try:
        item.expect_checked(0)
    except AXError as error:
        if error.reason == "unchecked":
            return
        raise
    raise AssertionError("Unexpected optional selection")


def exercise(ui, app):
    for choose in (False, True):
        with content_fixture(ui, app, "resource_optional_dependencies", fabric=True) as base:
            query, selected, dependencies = dependency_project(ui, "optional")
            print("Queue QA optional fixture", flush=True)
            project = dependencies[0]["project"]
            name = public_json(ui, "project/" + project)["title"][:128]
            ax = open_section(ui, app, "Mods")
            select_project(ui, ax, query, selected)
            if choose:
                ax.get_by_id(f"modrinth-queue/{selected['id']}").click()
                ax.get_by_id("download-queue-review").click()
            else:
                previous = catalog(ui, selected["project"], loader="fabric")[1]
                queued = ax.get_by_id("modrinth-queue/" + previous["id"])
                queued.click()
                install(ax, selected)
            panel = ax.get_by_id("download-queue-review-panel")
            panel.wait_until_visible(60)
            print("Queue QA optional panel", flush=True)
            identifier = f"download-optional/{project}"
            optional = ax.get_by_id(identifier)
            optional.wait_until_actionable()
            if not {"AXCheckBox", "id", "AXPress"}.issubset(optional.inspect()):
                raise AssertionError("Optional checkbox role")
            for dep in dependencies:
                try:
                    ax.get_by_id(identifier, name=f"{name} · {dep['file']}".replace("&", "")).run("visible", 0)
                    break
                except AXError as error:
                    if error.reason != "missing":
                        raise
            else:
                raise AssertionError("Optional dependency preview filename")
            apply = ax.get_by_id("download-optional-apply", name="Update Review")
            confirm = ax.get_by_id("download-queue-install")
            unchecked(optional)
            apply.expect_disabled()
            optional.click()
            optional.expect_checked()
            confirm.expect_disabled()
            apply.wait_until_actionable()
            optional.click()
            unchecked(optional)
            apply.expect_disabled()
            confirm.wait_until_actionable()
            print("Queue QA optional toggle", flush=True)
            optional.click()
            apply.click()
            confirm.wait_until_actionable(60)
            optional.expect_checked()
            apply.expect_disabled()
            ax.get_by_id("download-plan-selected/" + project).wait_until_visible()
            if not choose:
                ax.get_by_id("download-queue-cancel").click()
                panel.expect_absent()
                expect_absent(ui, base, "mods", selected)
                expect_absent(ui, base, "mods", dep)
                install(ax, selected)
                panel.wait_until_visible(60)
                unchecked(optional)
                ax.get_by_id("download-plan-selected/" + project).expect_absent()
                print("Queue QA optional cancel", flush=True)
            confirm.click()
            ax.get_by_id("download-status").wait_until_visible(120)
            if not choose:
                ax.get_by_id("modrinth-queue/" + previous["id"], name="Remove from Queue").wait_until_actionable()
                expect_absent(ui, base, "mods", previous)
                print("Queue QA other version retained", flush=True)
            ui.stop(app, menu=False)
            exact_file(ui, base, "mods", selected)
            if choose:
                exact_file(ui, base, "mods", dep)
            else:
                guest_check(ui, base + " && ".join("test ! -e " + shlex.quote("mods/" + version["file"]) for version in dependencies),
                            "Declined optional dependency installed")
            print("Queue QA optional bytes", choose, flush=True)
            if choose:
                original = shlex.quote("mods/" + selected["file"])
                extra = shlex.quote("mods/" + dep["file"])
                guest_check(ui, base + f"""
                    mkdir optional-saved
                    mv {original} optional-saved/root.jar
                    mv {extra} optional-saved/optional.jar
                    mv mods/.index optional-saved/index
                """, "Could not stage optional recheck")
                ax = open_section(ui, app, "Mods")
                select_project(ui, ax, query, selected)
                ax.get_by_id("modrinth-queue/" + selected["id"]).click()
                review = ax.get_by_id("download-queue-review")
                review.click()
                optional = ax.get_by_id(identifier)
                optional.click(60)
                ax.get_by_id("download-optional-apply").click()
                submit = ax.get_by_id("download-queue-install")
                submit.wait_until_actionable(60)
                optional.expect_checked()
                guest_check(ui, base + "mv optional-saved/optional.jar mods/Renamed.jar.disabled", "Could not add disabled dependency")
                submit.click()
                ax.get_by_id("download-status", name="An optional dependency is no longer available. Review the queue again.").wait_until_visible(60)
                print("Queue QA optional stale", flush=True)
                for filename in ("Renamed.jar.disabled", "Renamed.jar"):
                    if filename == "Renamed.jar":
                        guest_check(ui, base + "mv mods/Renamed.jar.disabled mods/Renamed.jar", "Could not enable dependency")
                    review.click()
                    submit.wait_until_actionable(60)
                    optional.expect_absent()
                    ax.get_by_id("download-queue-cancel").click()
                    exact_file(ui, base, "mods", dep, filename=filename)
                    expect_absent(ui, base, "mods", selected)
                    expect_absent(ui, base, "mods", dep)
                ui.stop(app, menu=False)
                guest_check(ui, base + "cmp -s ../mmc-pack.json ../original-profile.json", "Profile changed during review")
                print("Queue QA optional suppressed", flush=True)
    # Non-optional installs still use the native confirmation.
    with content_fixture(ui, app, "resource_optional_dependencies", fabric=True) as base:
        for key, query in (("iris", "Iris Shaders"), ("indium", "Indium"), ("lithium", "Lithium"), ("fabric-language-kotlin", "Fabric Language Kotlin")):
            releases = catalog(ui, key, loader="fabric")
            if not releases:
                continue
            root = releases[0]
            types = {item["dependency_type"] for item in root["dependencies"]}
            if "required" in types and "optional" not in types:
                break
        else:
            raise AssertionError("No required-only fixture")
        ax = open_section(ui, app, "Mods")
        select_project(ui, ax, query, root)
        install(ax, root)
        ax.get_by_role("AXButton", name="Install Files").wait_until_actionable(60)
        ax.get_by_role("AXButton", name="Cancel").click()
        expect_absent(ui, base, "mods", root)
        guest_check(ui, base + 'test "$(find mods -name "*.jar" | wc -l)" -eq 0', "Cancel installed a dependency")
        print("Queue QA required only native", flush=True)
