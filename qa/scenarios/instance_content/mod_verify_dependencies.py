# SPDX-License-Identifier: GPL-3.0-only
"""Verify missing, satisfied, and unrecognized Modrinth dependencies in Sheep."""

import re
import shlex
import subprocess
from ax import AXError

from ..accounts.instance_profile import select_instance
from ..instance_management.copy import fixture
from .online_resource_common import public_json
from .world_refresh import guest_check, set_filter

GAME_VERSION = "1.21.1"
IRIS_PROJECT = "YL57xq9U"
IRIS_VERSION = "zsoi0dso"
SODIUM_PROJECT = "AANobbMI"
SODIUM_RELEASE = "u1OEbNKx"


def exercise(ui, app):
    with fixture(ui, app, "mod_no_loader", unique=True) as root:
        base = root + 'test -f "WoolSource/$tag" && cd WoolSource/.minecraft\n'
        guest_check(ui, base + r"""
            printf '%s\n' '{"formatVersion":1,"components":[{"uid":"net.minecraft","version":"1.21.1","important":true}]}' > ../mmc-pack.json
            printf 'tagged' > mods/Willow.jar
        """, "Could not stage a no-loader fixture")
        ax = select_instance(ui, app)
        ax.get_by_id("sidebar-overview").click()
        ax.get_by_id("editor-nav-Mods").click()
        ax.get_by_id("mod-verify-dependencies-open").click()
        ax.get_by_id("mod-verify-dependencies-check").click()
        ax.get_by_id("mod-verify-dependencies-status", name="Select a supported mod loader before browsing Modrinth mods.").wait_until_visible()
        guest_check(ui, base + 'test "$(cat mods/Willow.jar)" = tagged', "No-loader check wrote mod data")
        print("Verify QA no loader", flush=True)
    verify_unrecognized(ui, app)
    verify_recognized(ui, app)


def verify_unrecognized(ui, app):
    with fixture(ui, app, "mod_verify_dependencies", unique=True) as root:
        base = root + 'test -f "WoolSource/$tag" && cd WoolSource/.minecraft\n'
        guest_check(ui, base + r'''
            printf '%s\n' '{"formatVersion":1,"components":[{"uid":"net.minecraft","version":"1.21.1","important":true},{"uid":"net.fabricmc.fabric-loader","version":"0.16.10","cachedName":"Fabric Loader"}]}' > ../mmc-pack.json
            mkdir verify-fixture
            printf '%s' '{"schemaVersion":1,"id":"wooljuniper","name":"Wool Juniper","version":"1.0"}' > verify-fixture/fabric.mod.json
            (cd verify-fixture && /usr/bin/zip -q Juniper.jar fabric.mod.json)
            cp verify-fixture/Juniper.jar mods/Juniper.jar
            printf '%s' '{"schemaVersion":1,"id":"woolyarrow","name":"Wool Yarrow","version":"1.0"}' > verify-fixture/fabric.mod.json
            (cd verify-fixture && /usr/bin/zip -q Yarrow.jar fabric.mod.json)
            cp verify-fixture/Yarrow.jar mods/Yarrow.jar.disabled
        ''', "Could not seed the tagged verification files")

        ax = select_instance(ui, app)
        ax.get_by_id("sidebar-overview").click()
        ax.get_by_id("editor-nav-Mods", name="Mods").click()
        launch = ax.get_by_id("mod-verify-dependencies-open", name="Verify Dependencies…")
        panel = ax.get_by_id("mod-verify-dependencies", name="Verify mod dependencies")
        check = ax.get_by_id("mod-verify-dependencies-check", name="Check on Modrinth")
        launch.click()
        panel.wait_until_visible()
        cancel = ax.get_by_id("mod-verify-dependencies-close", name="Cancel")
        for button in (check, cancel):
            if not {"AXButton", "id", "AXPress"}.issubset(button.inspect()):
                raise AssertionError("Missing accessible dependency action")
        if not {"AXGroup", "id"}.issubset(panel.inspect()):
            raise AssertionError("Missing dependency group")
        cancel.click()
        panel.expect_absent()

        ax.get_by_id("mod-row/1", name="Wool Yarrow").click()
        launch.click()
        check.click()
        print("Verify QA selected unknown", flush=True)
        ax.get_by_id("mod-verify-dependencies-summary", name="0 checked · 1 unverified").wait_until_visible(35)
        ax.get_by_id("mod-verify-dependencies-status", name="Modrinth could not verify any of these mods.").wait_until_visible()
        ax.get_by_id("mod-verify-dependencies-unchecked/0", name="Unverified · Yarrow.jar.disabled").wait_until_visible()
        ax.get_by_id("mod-verify-dependencies-close", name="Close").click()
        panel.expect_absent()
        # Reopening the section resets selection so this run includes both fixtures.
        ui.stop(app, menu=False)
        ax = select_instance(ui, app)
        ax.get_by_id("sidebar-overview").click()
        ax.get_by_id("editor-nav-Mods", name="Mods").click()
        ax.get_by_id("mod-verify-dependencies-open", name="Verify Dependencies…").click()
        ax.get_by_id("mod-verify-dependencies-check", name="Check on Modrinth").click()
        ax.get_by_id("mod-verify-dependencies-summary", name="0 checked · 2 unverified").wait_until_visible(45)
        ax.get_by_id("mod-verify-dependencies-unchecked/0", name="Unverified · Juniper.jar").wait_until_visible()
        ax.get_by_id("mod-verify-dependencies-unchecked/1", name="Unverified · Yarrow.jar.disabled").wait_until_visible()
        guest_check(ui, base + r'''
            cmp -s verify-fixture/Juniper.jar mods/Juniper.jar
            cmp -s verify-fixture/Yarrow.jar mods/Yarrow.jar.disabled
            test "$(cat mods/check)" = original
            test ! -e mods/.index
        ''', "Verification changed the files or platform metadata")
        print("Verified cancellation, single-mod and all-mod scope, and both unrecognized fixtures.", flush=True)


def asset(version, project):
    if (version["project_id"] != project or version["version_type"] != "release"
            or GAME_VERSION not in version["game_versions"] or "fabric" not in version["loaders"]):
        raise AssertionError("The public fixture is not the expected compatible Fabric release.")
    primary = [file for file in version["files"] if file.get("primary")]
    if len(primary) != 1:
        raise AssertionError("The public fixture does not have one primary file.")
    file = primary[0]
    digest = file.get("hashes", {}).get("sha512", "")
    if (not file.get("filename", "").endswith(".jar")
            or not file.get("url", "").startswith("https://cdn.modrinth.com/")
            or not re.fullmatch(r"[a-f0-9]{128}", digest)):
        raise AssertionError("The public fixture does not have a verifiable Modrinth archive.")
    return file["url"], digest


def seed_archive(ui, base, filename, file):
    url, sha512 = map(shlex.quote, file)
    output = shlex.quote("dependency-fixtures/" + filename)
    try:
        ui.shell(base + f"""
            /usr/bin/curl -fSs --proto '=https' --max-time 30 --max-filesize 16777216 {url} -o {output}
            test "$(/usr/bin/shasum -a 512 -- {output} | cut -d ' ' -f1)" = {sha512}
        """, timeout=40)
    except subprocess.SubprocessError:
        raise AssertionError("Could not fetch and verify the public fixture archive.") from None


def check_iris_dependencies(ui, app, status):
    ax = select_instance(ui, app)
    print("Verify QA source", flush=True)
    ax.get_by_id("sidebar-overview").click()
    ax.get_by_id("editor-nav-Mods", name="Mods").click()
    print("Verify QA filtering", flush=True)
    set_filter(ui, ax.get_by_id("instance-content-filter", name="Filter items"), "", "iris")
    iris = ax.get_by_id("mod-row/0")
    iris.click(30)
    iris.expect_selected()
    print("Verify QA selected Iris", flush=True)
    ax.get_by_id("mod-verify-dependencies-open", name="Verify Dependencies…").click(30)
    check = ax.get_by_id("mod-verify-dependencies-check", name="Check on Modrinth")
    if status.startswith("1 missing"):
        check.click()
        try:
            check.run("actionable", 0)
        except AXError as error:
            if error.reason != "disabled":
                raise
            print("Verify QA checking disabled", flush=True)
        ax.get_by_id("mod-verify-dependencies-close", name="Close").click()
        ax.get_by_id("mod-verify-dependencies").expect_absent()
        ax.get_by_id("mod-verify-dependencies-open").click()
        print("Verify QA reopened", flush=True)
    check.click()
    ax.get_by_id("mod-verify-dependencies-summary", name="1 checked · 0 unverified").wait_until_visible(60)
    ax.get_by_id("mod-verify-dependencies-status", name=status).wait_until_visible()
    ax.get_by_id("mod-verify-dependencies-unchecked/0").expect_absent()
    print("Verify QA result", flush=True)
    return ax


def verify_recognized(ui, app):
    with fixture(ui, app, "mod_verify_recognized", unique=True) as root:
        print("Verify QA fetching checked fixtures", flush=True)
        iris = public_json(ui, "version/" + IRIS_VERSION)
        iris_archive = asset(iris, IRIS_PROJECT)
        required = [dep for dep in iris["dependencies"] if dep["dependency_type"] == "required"]
        if len(required) != 1 or required[0].get("project_id") not in (None, SODIUM_PROJECT):
            raise AssertionError("The pinned Iris release no longer declares one Sodium requirement.")
        pinned = required[0].get("version_id")
        if not required[0].get("project_id") and not pinned:
            raise AssertionError("The Sodium requirement has no public project or version identifier.")
        if pinned and not re.fullmatch(r"[A-Za-z0-9_-]{1,64}", pinned):
            raise AssertionError("The public dependency version identifier is invalid.")
        sodium = public_json(ui, "version/" + (pinned or SODIUM_RELEASE))
        sodium_archive = asset(sodium, SODIUM_PROJECT)
        if any(dep["dependency_type"] == "required" for dep in sodium["dependencies"]):
            raise AssertionError("The Sodium fixture unexpectedly has required dependencies of its own.")

        base = root + 'set -o pipefail\ntest -f "WoolSource/$tag" && cd WoolSource/.minecraft\n'
        guest_check(ui, base + r'''
            mkdir dependency-fixtures
            printf '%s\n' '{"formatVersion":1,"components":[{"uid":"net.minecraft","version":"1.21.1","important":true},{"uid":"net.fabricmc.fabric-loader","version":"0.16.10","cachedName":"Fabric Loader"}]}' > ../mmc-pack.json
            cp ../mmc-pack.json dependency-fixtures/profile.json
        ''', "Could not prepare the tagged Fabric fixture")
        seed_archive(ui, base, "Iris.jar", iris_archive)
        seed_archive(ui, base, "Sodium.jar", sodium_archive)
        guest_check(ui, base + r'''
            cp dependency-fixtures/Iris.jar mods/Iris.jar
            cp -R mods dependency-fixtures/baseline
        ''', "Could not install the checked Iris fixture")

        print("Verify QA missing", flush=True)
        ax = check_iris_dependencies(ui, app, "1 missing required dependency.")
        missing = ax.get_by_id("mod-verify-dependencies-missing/0")
        if pinned:
            missing = ax.get_by_id("mod-verify-dependencies-missing/0",
                                   name=f"Missing · Sodium · {sodium['name'][:128]}")
        missing.wait_until_visible()
        ui.stop(app, menu=False)
        unchanged = ("diff -rq mods dependency-fixtures/baseline >/dev/null"
                     " && cmp -s ../mmc-pack.json dependency-fixtures/profile.json")
        guest_check(ui, base + unchanged, "Reporting a missing dependency altered the tagged instance")

        guest_check(ui, base + r'''
            cp dependency-fixtures/Sodium.jar mods/Sodium.jar
            cp dependency-fixtures/Sodium.jar dependency-fixtures/baseline/Sodium.jar
        ''', "Could not add the declared Sodium fixture")
        print("Verify QA complete", flush=True)
        ax = check_iris_dependencies(ui, app, "All required dependencies for the checked mods are installed.")
        ax.get_by_id("mod-verify-dependencies-missing/0").expect_absent()
        ui.stop(app, menu=False)
        guest_check(ui, base + unchanged, "Verifying the satisfied dependency altered the tagged instance")
        print("Verify QA multi-root", flush=True)
        ax = select_instance(ui, app)
        ax.get_by_id("sidebar-overview").click()
        ax.get_by_id("editor-nav-Mods").click()
        ax.get_by_id("mod-verify-dependencies-open").click()
        ax.get_by_id("mod-verify-dependencies-check").click()
        ax.get_by_id("mod-verify-dependencies-summary", name="2 checked · 0 unverified").wait_until_visible(60)
        ax.get_by_id("mod-verify-dependencies-status", name="All required dependencies for the checked mods are installed.").wait_until_visible()
        ui.stop(app, menu=False)
        guest_check(ui, base + unchanged, "Multi-root verification modified files")
        print("Verified a recognized missing dependency and a satisfied dependency after restart.", flush=True)
