# SPDX-License-Identifier: GPL-3.0-only
import re
import time


def expect_quiet_abort(ax):
    for identifier in ("launcher-error-dialog", "launcher-error", "library-status"):
        ax.get_by_id(identifier).expect_absent()


def expect_console_diagnostic(ax, message):
    ax.get_by_id("sidebar-launch", name="Launch").wait_until_actionable(60)
    expect_quiet_abort(ax)
    ax.get_by_id("sidebar-logs").click()
    ax.get_by_id("console-search").fill("[Launcher] " + message)
    ax.get_by_id("console-next").click()
    ax.get_by_id("console-search-status", name="Match 1 of 1").wait_until_visible()


def launch_control(ui, app):
    """Check the selected instance's action row. No game process is started."""
    from ..instance_management.restore_selection import selected
    ui.launch(app)
    ax = ui.ax(app)
    selected(ax, "Seed", "WoolTest", click=True)
    sidebar = ax.within("instance-sidebar")
    for key, label in (("launch", "Launch"), ("overview", "Edit Instance")):
        button = sidebar.get_by_id("sidebar-" + key, name=label).wait_until_actionable()
        if not {"AXButton", "id", "AXPress"}.issubset(button.inspect()):
            raise AssertionError("Missing sidebar semantics for " + label)
    deadline = time.monotonic() + 15
    ui.wait("Edit Instance", sidebar=True)
    while True:
        # Constrain matching to the selected instance's sidebar. The play
        # glyph can be recognized as an extra character before the label.
        for label, x, y in ui.labels + ui.enlarged_words():
            if x > 850 and y > 150 and re.fullmatch(r".{0,3}launch.{0,2}", label.strip(), re.I):
                if ui.instance_name(app) != "WoolTest":
                    raise AssertionError("Unexpected instance selected")
                ui.stop(app, menu=False)
                return
        if time.monotonic() > deadline:
            raise TimeoutError("Selected instance has no visible Launch action")
        ui.words()
