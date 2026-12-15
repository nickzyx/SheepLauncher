# SPDX-License-Identifier: GPL-3.0-only
"""Refresh the catalog from both creation entry points and cancel the draft."""
import uuid

from ax import AXError

from ..instance_management.copy import fixture


def sample_refresh(scope, identifier, label):
    try:
        scope.get_by_id(identifier, name=label).wait_until_visible(0)
    except AXError as exc:
        if exc.reason != "missing":
            raise
        print("Catalog refresh completed before the loading probe.", flush=True)
        return
    try:
        scope.get_by_id(identifier, name=label).expect_disabled()
    except AXError as exc:
        if exc.reason != "missing":
            raise
    else:
        print("Catalog refresh disabled while loading.", flush=True)


def refresh_minecraft_catalog(ui, app):
    with fixture(ui, app, "refresh-minecraft-catalog", unique=True) as root:
        name = "WoolCatalog-" + uuid.uuid4().hex[:8]
        ui.launch(app)
        ax = ui.ax(app)
        ax.get_by_id("add-instance").click(45)
        dialog = ax.within("creation-dialog")
        draft = dialog.get_by_id("creation-instance-name")
        draft.fill(name)
        refresh = dialog.get_by_id("refresh-minecraft-versions", name="Refresh")
        refresh.wait_until_actionable(45)
        if not {"AXButton", "AXPress"}.issubset(refresh.inspect()):
            raise AssertionError("The creation dialog refresh action is inaccessible.")
        refresh.click()
        sample_refresh(dialog, "refresh-minecraft-versions", "Refreshing…")
        status = dialog.get_by_id(
            "creation-version-catalog-feedback", name="Minecraft versions refreshed."
        )
        status.wait_until_visible(60)
        draft.run("value", value=name)
        if "AXGroup" not in status.inspect():
            raise AssertionError("The catalog feedback has an unexpected accessibility role.")
        refresh.wait_until_actionable()
        print("Catalog dialog refresh retained the creation draft.", flush=True)
        dialog.get_by_id("close-dialog").click()
        ax.get_by_id("creation-dialog").expect_absent()

        ax.get_by_id("open-command-palette").click()
        ax.get_by_id("command-palette").wait_until_visible()
        ui.type("new instance")
        ax.get_by_id("create_instance").click()
        ax.get_by_id("creation-instance-name").fill(name)
        ax.get_by_id("palette-create-version-field").click()
        search = ax.get_by_id("palette-creation-version-search")
        search.fill("1.20.1 release")
        release = ax.get_by_id("minecraft-version/1.20.1")
        release.wait_until_actionable(45)
        if "AXRadioButton" not in release.inspect():
            raise AssertionError("Expected a version radio button.")
        release.click()
        version = ax.get_by_id("palette-create-version-field", name="1.20.1")
        version.wait_until_visible()
        print("Catalog palette selected version 1.20.1.", flush=True)
        version.click()
        search.fill("1.20.1 release")
        release.wait_until_actionable()
        refresh = ax.get_by_id("palette-refresh-minecraft-versions", name="Refresh versions")
        if not {"AXButton", "AXPress"}.issubset(refresh.inspect()):
            raise AssertionError("The palette refresh action is inaccessible.")
        refresh.click()
        sample_refresh(ax, "palette-refresh-minecraft-versions", "Refreshing versions…")
        feedback = ax.get_by_id(
            "palette-version-catalog-feedback", name="Minecraft versions refreshed."
        ).wait_until_visible(60)
        if "AXGroup" not in feedback.inspect():
            raise AssertionError("Expected palette catalog status.")
        refresh.wait_until_actionable()
        search.run("value", value="1.20.1 release")
        release.wait_until_actionable()
        ui.key("esc")
        version.wait_until_visible()
        ax.get_by_id("creation-instance-name").run("value", value=name)
        print("Catalog palette refresh retained search and draft.", flush=True)
        ui.key("esc")
        ax.get_by_id("creation-instance-name").expect_absent()
        ax.get_by_id("command-palette").wait_until_visible()
        ui.key("esc")
        ax.get_by_id("command-palette").expect_absent()
        print("Catalog palette creation cancelled.", flush=True)
        ui.stop(app, menu=False)
        ui.shell(root + f'''
            test ! -e "{name}" && test ! -L "{name}"
            test -s ../meta/net.minecraft/index.json
        ''')
