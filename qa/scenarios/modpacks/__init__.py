# SPDX-License-Identifier: GPL-3.0-only


def modrinth(ui, app):
    ui.launch(app)
    ax = ui.ax(app)
    ax.get_by_id("instance/Seed").click(50)
    ax.get_by_id("instance-sidebar", name="Selected instance: WoolTest").wait_until_visible()
    ax.get_by_id("add-instance").click()
    ax.get_by_id("creation-dialog").wait_until_visible()
    ax.get_by_id("confirm-dialog").wait_until_actionable(60)
    ax.get_by_id("creation-icon-open", name="Instance icon: Grass · Default").wait_until_visible()
    source = ax.within("creation-dialog").get_by_id("creation-source/modrinth", name="Modrinth")
    if not {"AXButton", "AXPress", "id"}.issubset(source.inspect()):
        raise AssertionError("Expected the Modrinth provider button")
    ax.get_by_id("creation-source/custom", name="Custom, selected").wait_until_visible()
    source.click()
    ax.get_by_id("creation-source/modrinth", name="Modrinth, selected").wait_until_visible()
    ax.get_by_id("creation-source/custom", name="Custom").wait_until_visible()
    ax.get_by_id("pack-query", name="Search modpacks").wait_until_visible()
    if "AXTextField" not in ax.get_by_id("pack-query").inspect():
        raise AssertionError("Search modpacks should be a text field")
    for old in ("search-packs", "next-packs", "previous-packs"):
        ax.get_by_id(old).expect_absent()
    ax.get_by_id("creation-icon-open", name="Instance icon: Source default").wait_until_visible()
    print("Icon Modrinth preview uses source default", flush=True)
    ui.key("esc")
    ax.get_by_id("creation-dialog").expect_absent()
    ui.stop(app, menu=False)


def curseforge_notice(ui, app):
    ax = ui.ax(app)
    ax.get_by_id("add-instance").click()
    ax.get_by_id("creation-dialog").wait_until_visible()
    ax.get_by_id("confirm-dialog").wait_until_actionable(60)
    ax.get_by_id("creation-icon-open", name="Instance icon: Grass · Default").wait_until_visible()
    dialog = ax.within("creation-dialog")
    source = dialog.get_by_id("creation-source/curseforge", name="CurseForge")
    if not {"AXButton", "AXPress", "id"}.issubset(source.inspect()):
        raise AssertionError("Expected the CurseForge provider button")
    dialog.get_by_id("creation-source/custom", name="Custom, selected").wait_until_visible()
    source.click()
    dialog.get_by_id("creation-source/curseforge", name="CurseForge, selected").wait_until_visible()
    dialog.get_by_id("creation-source/custom", name="Custom").wait_until_visible()
    notice = dialog.get_by_id("creation-curseforge-notice", name="CurseForge is not available in Sheep Launcher yet.")
    notice.wait_until_visible()
    if "AXGroup" not in notice.inspect():
        raise AssertionError("Missing accessible CurseForge notice")
    print("Template CurseForge notice verified.", flush=True)
    ax.get_by_id("creation-icon-open", name="Instance icon: Source default").wait_until_visible()
    print("Icon CurseForge preview uses source default", flush=True)
    ui.key("esc")
