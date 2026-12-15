# SPDX-License-Identifier: GPL-3.0-only
import shlex
from .online_resource_common import (
    catalog, content_fixture, exact_file, expect_absent, latest, open_section, select_project, public_json,
)
from .world_refresh import guest_check


def exercise(ui, app):
    with content_fixture(ui, app, "resource_bulk_queue") as base:
        second = latest(ui, "bare-bones")
        for slug, title in (("faithful-32x", "Faithful 32x"), ("fresh-animations", "Fresh Animations"), ("minecraft-faithful", "Faithful"), ("stay-true", "Stay True")):
            variants = catalog(ui, slug)
            if len(variants) >= 2:
                break
        if len(variants) < 2:
            raise AssertionError("The fixture needs at least two compatible releases")
        first, previous = variants[:2]
        names = {item["project"]: public_json(ui, "project/" + item["project"])["title"] for item in (first, second)}
        print("Queue QA public releases", flush=True)
        ax = open_section(ui, app, "Resource Packs")
        queue = ax.get_by_id("download-queue", name="Download queue")
        review = ax.get_by_id("download-queue-review", name="Review Queue")
        panel = ax.get_by_id("download-queue-review-panel", name="Review Downloads")
        submit = ax.get_by_id("download-queue-install", name="Install Queue")
        clear = ax.get_by_id("download-queue-clear", name="Clear Queue")

        def button(control):
            control.wait_until_actionable(45)
            if not {"id", "AXPress", "AXButton"}.issubset(control.inspect()):
                raise AssertionError("Missing queue action")
            return control

        def count(number):
            ax.get_by_id("download-queue-count", name=f"Queued · {number}").wait_until_visible()

        def toggle(version, remove=False):
            control = ax.get_by_id("modrinth-queue/" + version["id"], name="Remove from Queue" if remove else "Queue")
            button(control).click()

        def plan():
            button(review).click()
            panel.wait_until_visible(65)
            ax.get_by_role("AXButton", name="CurseForge").expect_absent()
            if not {"AXGroup","id"}.issubset(panel.inspect()):
                raise AssertionError("Missing queue review group")
            for version in (first, second):
                label = names[version["project"]] + " · " + version["file"]
                ax.get_by_id("download-plan-selected/" + version["project"], name=label.replace("&", "")).wait_until_visible()
            ax.get_by_id("download-plan-manual").expect_absent()
            button(submit)

        select_project(ui, ax, title, first)
        toggle(previous)
        count(1)
        toggle(first)
        count(1)
        ax.get_by_id("modrinth-queue/" + previous["id"], name="Queue").wait_until_actionable()
        toggle(first, True)
        queue.expect_absent()
        toggle(first)
        button(clear).click()
        queue.expect_absent()
        toggle(first)
        button(ax.get_by_id("download-queue-remove/" + first["project"])).click()
        queue.expect_absent()
        print("Queue QA swap and removal", flush=True)
        toggle(first)
        ax.get_by_id("editor-nav-Shader Packs").click()
        ax.get_by_id("instance-content-browse-downloads").click()
        ax.get_by_id("download-search").wait_until_actionable(35)
        queue.expect_absent()
        ax.get_by_id("editor-nav-Resource Packs").click()
        ax.get_by_id("instance-content-browse-downloads").click()
        select_project(ui, ax, title, first)
        queue.expect_absent()
        toggle(first)
        ax.get_by_id("download-projects").click()
        select_project(ui, ax, "Bare Bones", second, before=title)
        toggle(second)
        count(2)
        ax.get_by_id("download-projects").click()
        ax.get_by_role("AXButton", name="CurseForge").wait_until_visible()
        if not {"AXGroup","id"}.issubset(queue.inspect()):
            raise AssertionError("Missing queue group")
        for version in (first, second):
            button(ax.get_by_id("download-queue-remove/" + version["project"]))
        print("Queue QA across searches", flush=True)
        plan()
        button(ax.get_by_id("download-queue-cancel", name="Cancel")).click()
        panel.expect_absent()
        count(2)
        expect_absent(ui, base, "resourcepacks", first)
        expect_absent(ui, base, "resourcepacks", second)
        print("Queue QA canceled", flush=True)
        plan()
        path = shlex.quote("resourcepacks/" + second["file"])
        guest_check(ui, base + f"test ! -e {path} && printf tagged > {path}", "Could not seed a second-file collision")
        submit.click()
        ax.get_by_id("download-status", name=f"Could not install {second['file']}. A file with this name is already present in the instance.").wait_until_visible(120)
        count(2)
        expect_absent(ui, base, "resourcepacks", first)
        guest_check(ui, base + f'test "$(cat {path})" = tagged && rm -- {path}', "Collision modified the existing tagged file")
        print("Queue QA rollback", flush=True)
        plan()
        submit.click()
        ax.get_by_id("download-status", name="Installed 2 queued projects.").wait_until_visible(120)
        queue.expect_absent()
        ui.stop(app, menu=False)
        exact_file(ui, base, "resourcepacks", first)
        exact_file(ui, base, "resourcepacks", second)
        ax = open_section(ui, app, "Resource Packs", browse=False)
        ax.get_by_id("resource-count", name="2 installed and enabled").wait_until_visible()
        ui.stop(app, menu=False)
        guest_check(ui, base + 'cmp -s ../mmc-pack.json ../original-profile.json && test "$(cat resourcepacks/check)" = original', "Queue changed unrelated data")
        print("Queue QA restart", flush=True)
