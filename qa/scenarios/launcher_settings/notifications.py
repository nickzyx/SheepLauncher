# SPDX-License-Identifier: GPL-3.0-only
from . import open_page
from .playtime import guest
from .runtime_parity import select_section
from .sorting import preferences
from ..instance_management.copy import fixture


def position(ui, app):
    with fixture(ui, app, "notification_position", unique=True) as root, preferences(ui, app, root) as base:
        guest(ui, base + """sed -i '' '/^NotificationPosition=/d' "$localcfg" """)
        ui.launch(app)
        open_page(ui, app, "Notifications")
        ax = ui.ax(app)
        choices = ax.within("notification-position")
        choices.get_by_id("notification-position/bottom-right", name="Bottom right").expect_checked()
        for key in ("bottom-left", "bottom-center", "bottom-right", "top-left", "top-right", "top-center"):
            option = choices.get_by_id(f"notification-position/{key}", name=key.replace("-", " ").capitalize())
            option.click()
            option.expect_checked()
            guest(ui, base + f"""grep -Fxq 'NotificationPosition={key}' "$localcfg" """)
        ui.stop(app, menu=False)

        ui.launch(app)
        open_page(ui, app, "Notifications")
        ax = ui.ax(app)
        ax.within("notification-position").get_by_id("notification-position/top-center").expect_checked()
        select_section(ui, ax, "Environment Variables")
        ax.get_by_id("launcher-env-add").click()
        ax.get_by_id("launcher-env-save-new", name="Save Variable").click()
        ax.get_by_id("preferences-status-dialog", name="Displayed top center").wait_until_visible()
        dialog = ax.within("preferences-status-dialog")
        dialog.get_by_id("preferences-status", name="Enter a valid environment variable name and value.").wait_until_visible()
        dialog.get_by_id("preferences-status-close", name="Dismiss status").click()
        ax.get_by_id("preferences-status-dialog").expect_absent()
