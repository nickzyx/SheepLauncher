# SPDX-License-Identifier: GPL-3.0-only
from ..launcher_settings import open_page


def installation(ui, app):
    open_page(ui, app, "Java")
    ui.wait("Java Installation")
    ui.wait("Java Executable")
