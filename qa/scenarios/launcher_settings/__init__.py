# SPDX-License-Identifier: GPL-3.0-only
"""Check global options without changing the persistent QA preferences."""


def open_page(ui, app, page):
    ui.click("Settings")
    ui.click(page, leftmost=True, exact=True)


def general(ui, app):
    open_page(ui, app, "General")
    ui.wait("Sort instances by")
    ui.wait("When renaming an instance")


def minecraft(ui, app):
    open_page(ui, app, "Minecraft")
    ui.wait("Game Window")
    ui.wait("Start Minecraft maximized")


def theme_editor(ui, app):
    ui.launch(app)
    ax = ui.ax(app)
    ax.get_by_id("instance/Seed").wait_until_visible(45)
    open_page(ui, app, "Appearance")
    page = ax.get_by_id("launcher-settings-page", name="Appearance")
    page.wait_until_visible()
    ax.get_by_id("launcher-settings-search").fill("Import Theme")
    ui.click("Appearance", leftmost=True, exact=True)
    ax.get_by_id("edit-theme").click()
    ui.wait("Theme name")
    print("Drop QA theme editor opened", flush=True)
    ax.get_by_id("theme-name").wait_until_visible()
    ax.get_by_id("cancel-theme").click()
    ui.wait_gone("Theme name")
    ui.wait("Edit Theme")
    page.wait_until_visible()
    ui.stop(app, menu=False)
    print("Drop QA theme editor canceled without saving", flush=True)
