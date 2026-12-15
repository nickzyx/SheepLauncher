# SPDX-License-Identifier: GPL-3.0-only
import shlex
from ax import AXError

from .online_resource_common import (
    catalog, content_fixture, exact_file, expect_absent, latest, open_section, select_project, public_json,
)
from .world_refresh import guest_check


def dependency_project(ui, kind):
    sources = (
        ("sodium-extra", "Sodium Extra"),
        ("iris", "Iris Shaders"),
        ("indium", "Indium"),
        ("continuity", "Continuity"),
        ("modmenu", "Mod Menu"),
    )
    for key, query in sources:
        version = latest(ui, key, loader="fabric")
        for item in version["dependencies"]:
            slug = item.get("project_id")
            if item.get("dependency_type") == kind and slug:
                candidates = catalog(ui, slug, loader="fabric")
                pinned = item.get("version_id")
                matches = [entry for entry in candidates if not pinned or entry["id"] == pinned]
                if matches:
                    return query, version, matches
    raise AssertionError(f"No known public fixture declares an eligible {kind} dependency.")


def verify_any_candidate(ui, base, options):
    checks = [
        "(test -f " + shlex.quote("mods/" + version["file"])
        + ' && test "$(/usr/bin/shasum -a 512 -- '
        + shlex.quote("mods/" + version["file"]) + ' | cut -d " " -f1)" = '
        + shlex.quote(version["sha512"]) + ")"
        for version in options[:80]
    ]
    guest_check(ui, base + " || ".join(checks),
                "The downloaded dependency did not match a compatible public project version")


def required_plan(ui, ax, selected):
    pending = [selected]
    chosen = {}
    while pending:
        current = pending.pop()
        for requirement in current["dependencies"]:
            if requirement["dependency_type"] != "required":
                continue
            project = requirement.get("project_id")
            pinned = requirement.get("version_id")
            if not project and pinned:
                project = public_json(ui, "version/" + pinned)["project_id"]
            if not project or project == selected["project"] or project in chosen:
                continue
            identifier = "download-plan-required/" + project
            ax.get_by_id(identifier).wait_until_visible()
            name = public_json(ui, "project/" + project)["title"][:128]
            parent = public_json(ui, "project/" + current["project"])["title"][:128]
            for version in catalog(ui, project, loader="fabric"):
                if pinned and version["id"] != pinned:
                    continue
                title = f"Required · {name} · {version['file']} · Required by {parent}"
                try:
                    ax.get_by_id(identifier, name=title.replace("&", "")).run("visible", 0)
                except AXError as error:
                    if error.reason != "missing":
                        raise
                    continue
                chosen[project] = version
                pending.append(version)
                break
            else:
                raise AssertionError("Required preview did not match a compatible version filename")
    if not chosen:
        raise AssertionError("Expected a required preview")
    return list(chosen.values())


def exercise(ui, app):
    with content_fixture(ui, app, "resource_dependencies", fabric=True) as base:
        query, selected, dependencies = dependency_project(ui, "required")
        print("Queue QA required project", flush=True)
        ax = open_section(ui, app, "Mods")
        select_project(ui, ax, query, selected)
        ax.get_by_id(f"modrinth-queue/{selected['id']}").click()
        ax.get_by_id("download-queue-review").click()
        ax.get_by_id("download-queue-review-panel").wait_until_visible(50)
        ax.get_by_id(f"download-plan-required/{dependencies[0]['project']}").wait_until_visible()
        planned = required_plan(ui, ax, selected)
        print("Queue QA required plan", len(planned), flush=True)
        ax.get_by_id("download-queue-cancel").click()
        expect_absent(ui, base, "mods", selected)
        for version in planned:
            expect_absent(ui, base, "mods", version)
        # Adding an already-required project explicitly should retain the parent label.
        explicit = planned[0]
        project = explicit["project"]
        dep_name = public_json(ui, "project/" + project)["title"]
        parent = public_json(ui, "project/" + selected["project"])["title"]
        ax.get_by_id("download-projects").click()
        select_project(ui, ax, dep_name, explicit, before=query)
        ax.get_by_id("modrinth-queue/" + explicit["id"]).click()
        ax.get_by_id("download-queue-review").click()
        ax.get_by_id("download-queue-review-panel").wait_until_visible(50)
        label = f"{dep_name} · {explicit['file']} · Required by {parent}"
        ax.get_by_id("download-plan-selected/" + project, name=label.replace("&", "")).wait_until_visible()
        ax.get_by_id("download-plan-required/" + project).expect_absent()
        print("Queue QA explicit parent", flush=True)
        ax.get_by_id("download-queue-cancel").click()
        ax.get_by_id("download-queue-remove/" + project).click()
        ax.get_by_id("download-queue-review").click()
        ax.get_by_id("download-queue-review-panel").wait_until_visible(50)
        if required_plan(ui, ax, selected) != planned:
            raise AssertionError("Required queue changed after cancellation")
        ax.get_by_id("download-queue-install").click(50)
        ax.get_by_id("download-status").wait_until_visible(90)
        count = int(ui.shell(base + """find mods -maxdepth 1 -type f -name '*.jar' | wc -l"""))
        print("Queue QA tagged archive count", count, flush=True)
        if count != len(planned) + 1:
            raise AssertionError("Missing required archive or selected file")
        noun = "dependency" if count == 2 else "dependencies"
        ax.get_by_id("download-status", name=f"Installed 1 queued project. Installed {count-1} required {noun}.").wait_until_visible(5)
        ui.stop(app, menu=False)
        exact_file(ui, base, "mods", selected)
        for version in planned:
            exact_file(ui, base, "mods", version)

        original = shlex.quote("mods/" + selected["file"])
        other = shlex.quote("mods/" + explicit["file"])
        guest_check(ui, base + f"""
            mkdir saved-queue
            mv {original} saved-queue/root.jar
            mv {other} mods/Renamed.jar
            mv mods/.index saved-queue/index
            stat -f %i mods/Renamed.jar > saved-queue/inode
        """, "Could not stage the installed dependency check")
        ax = open_section(ui, app, "Mods")
        select_project(ui, ax, query, selected)
        ax.get_by_id("modrinth-install/" + selected["id"]).click()
        if any(item["dependency_type"] == "optional" for item in selected["dependencies"]):
            ax.get_by_id("download-queue-review-panel").wait_until_visible(60)
            ax.get_by_id("download-plan-installed/" + explicit["project"]).wait_until_visible()
            ax.get_by_id("download-queue-cancel").click()
            print("Queue QA optional review cancel", flush=True)
        else:
            ax.get_by_role("AXButton", name="Install Files").wait_until_actionable(45)
            ax.get_by_role("AXButton", name="Cancel").click()
            print("Queue QA native cancel", flush=True)
        expect_absent(ui, base, "mods", selected)
        ax.get_by_id("modrinth-queue/" + selected["id"]).click()
        review = ax.get_by_id("download-queue-review")
        submit = ax.get_by_id("download-queue-install")
        review.click()
        submit.wait_until_actionable(45)
        for dep in planned:
            name = public_json(ui, "project/" + dep["project"])["title"]
            filename = "Renamed.jar" if dep == explicit else dep["file"]
            title = f"Already installed · {name} · {filename} · Required by {parent}"
            ax.get_by_id("download-plan-installed/" + dep["project"], name=title.replace("&", "")).wait_until_visible()
            ax.get_by_id("download-plan-required/" + dep["project"]).expect_absent()
        print("Queue QA installed labels", flush=True)
        guest_check(ui, base + "mv mods/Renamed.jar mods/Changed.jar", "Could not alter the selected dependency path")
        submit.click()
        ax.get_by_id("download-status", name="Review the installation plan again. The files or dependency settings have changed.").wait_until_visible(60)
        expect_absent(ui, base, "mods", selected)
        exact_file(ui, base, "mods", explicit, filename="Changed.jar")
        guest_check(ui, base + "mv mods/Changed.jar mods/Renamed.jar", "Could not restore the synthetic filename")
        print("Queue QA stale", flush=True)
        review.click()
        submit.click(60)
        ax.get_by_id("download-status", name="Installed 1 queued project.").wait_until_visible(90)
        ui.stop(app, menu=False)
        exact_file(ui, base, "mods", selected)
        for dep in planned:
            exact_file(ui, base, "mods", dep, filename="Renamed.jar" if dep == explicit else dep["file"])
        guest_check(ui, base + f"""
            test ! -e {other}
            stat -f %i mods/Renamed.jar | cmp -s - saved-queue/inode
            cmp -s ../mmc-pack.json ../original-profile.json
        """, "Satisfied dependency was rewritten or duplicated")
