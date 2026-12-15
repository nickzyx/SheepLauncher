# SPDX-License-Identifier: GPL-3.0-only


def minecraft(ui, app):
    from .window_size import expect_inherited
    ui.launch(app)
    ax = ui.ax(app)
    ax.get_by_id("instance/Seed", name="WoolTest").click(45)
    ax.get_by_id("instance-sidebar", name="Selected instance: WoolTest").wait_until_visible()
    ax.get_by_id("sidebar-overview").click()
    ax.get_by_id("editor-nav-Version").wait_until_actionable()
    ax.get_by_id("editor-nav-Minecraft").click()
    override = ax.get_by_id("instance-window-override", name="Override launcher game window settings")
    override.wait_until_actionable()
    expect_inherited(override, ax.get_by_id("instance-window-width"), ax.get_by_id("instance-window-height"))
    ui.wait("Game Window")
    ui.stop(app, menu=False)
