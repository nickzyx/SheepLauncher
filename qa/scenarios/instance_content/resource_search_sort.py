# SPDX-License-Identifier: GPL-3.0-only
"""Verify five Modrinth sort orders independently against public search results."""
import json
from ax import AXError
from .online_resource_common import GAME, content_fixture, open_section, public_json
from .world_refresh import guest_check

SORTS = {"relevance":"Relevance", "downloads":"Downloads", "follows":"Follows",
         "newest":"Newest", "updated":"Last Updated"}


def exercise(ui, app):
    with content_fixture(ui, app, "resource_search_sort") as base:
        facets = json.dumps([[f"versions:{GAME}"], ["project_type:resourcepack"]], separators=(",", ":"))
        def projects(sort, offset=0):
            rows = public_json(ui, "search", offset=offset, limit=25, query="pack", index=sort, facets=facets)["hits"]
            # Prism ModrinthPackIndex classifies mixed datapack projects as data packs.
            def resource_pack(row):
                return (row["project_type"] == "resourcepack" and "datapack" not in row.get("loaders", [])
                        and "datapack" not in row.get("all_project_types", []))
            if sort == "relevance":
                print("Search QA second result eligible", resource_pack(rows[1]), flush=True)
            rows = [row for row in rows if resource_pack(row)]
            if len(rows) < 5:
                raise AssertionError("Too few public results to verify sorting")
            return rows

        ax = open_section(ui, app, "Resource Packs")
        field = ax.get_by_id("download-search-query")
        search = ax.get_by_id("download-search", name="Search")
        group = ax.get_by_id("download-sort", name="Sort by")
        search.wait_until_actionable(45)
        if not {"AXGroup", "id"}.issubset(group.inspect()):
            raise AssertionError("Missing accessible sort group")

        def selected(key):
            return ax.get_by_id("download-sort/" + key, name=SORTS[key] + ", selected").wait_until_actionable(40)

        def project(entry):
            return ax.get_by_id("modrinth-versions/" + entry["project_id"])

        def choose(key):
            print("Search QA " + key, flush=True)
            button = ax.get_by_id("download-sort/" + key)
            if not {"AXButton", "id", "AXPress"}.issubset(button.inspect()):
                raise AssertionError("Missing accessible sort option")
            button.click()
            try:
                button.run("actionable", 0)
            except AXError as error:
                if error.reason != "disabled":
                    raise
                print("Search QA disabled while loading", flush=True)
            selected(key)

        def check_page(key, offset=0):
            rows = projects(key, offset)
            for index, hit in enumerate(rows[:3]):
                try:
                    project(hit).wait_until_visible(4)
                except AXError:
                    matches = []
                    for candidate in rows[:10]:
                        try:
                            project(candidate).run("visible", 0)
                            matches.append(True)
                        except AXError:
                            matches.append(False)
                    print("Search QA catalog matches", key, index, matches, flush=True)
                    raise
            print("Search QA results matched", key, offset, flush=True)
            field.run("value", value="pack")
            if offset == 0:
                ax.get_by_id("download-previous").expect_disabled()
            return rows

        selected("relevance")
        field.fill("pack")
        choose("downloads")
        downloads = check_page("downloads")
        positions = []
        for rank, entry in enumerate(downloads[:6]):
            try:
                y = ui.wait(entry["title"], timeout=1.5)[1]
            except TimeoutError:
                continue
            positions.append((rank, y))
            if len(positions) == 2:
                break
        if len(positions) != 2 or positions[0][1] >= positions[1][1]:
            raise AssertionError("The first visible downloaded projects did not follow the public sort order")
        print("Search QA visible order", flush=True)
        next_page = ax.get_by_id("download-next", name="Next")
        previous = ax.get_by_id("download-previous", name="Previous")
        next_page.click()
        previous.wait_until_actionable(35)
        check_page("downloads", 25)
        previous.click()
        selected("downloads")
        check_page("downloads")
        next_page.click()
        previous.wait_until_actionable(35)
        choose("newest")
        newest = check_page("newest")
        previous.expect_disabled()
        unique = [hit for hit in downloads if hit["project_id"] not in {v["project_id"] for v in newest}]
        if not unique:
            raise AssertionError("The chosen orders do not distinguish result sets")
        project(unique[0]).expect_absent()
        for key in ("follows", "updated", "relevance"):
            choose(key)
            rows = check_page(key)
        field.fill("x" * 257)
        choose("downloads")
        ax.get_by_id("download-status", name="Invalid Modrinth search query or page.").wait_until_visible()
        project(rows[0]).expect_absent()
        next_page.expect_absent()
        field.fill("pack")
        choose("downloads")
        check_page("downloads")
        ax.get_by_id("download-status").expect_absent()
        print("Search QA recovered", flush=True)
        ax.get_by_id("editor-nav-Resource Packs").click()
        ax.get_by_id("instance-content-browse-downloads").click()
        selected("relevance")
        field.run("value", value="")
        guest_check(ui, base + 'test "$(cat resourcepacks/check)" = original && cmp -s ../mmc-pack.json ../original-profile.json',
                    "Sorting altered local resources or the instance profile")
