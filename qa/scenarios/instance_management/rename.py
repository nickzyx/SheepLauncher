# SPDX-License-Identifier: GPL-3.0-only
"""Verify that an instance display-name rename persists after restart."""

import time


ORIGINAL_NAME = "WoolTest"
NEW_NAME = "woolproof"


def _wait_for_config_name(ui, app, expected, timeout=18):
    deadline = time.monotonic() + timeout
    while True:
        name = ui.instance_name(app)
        if name == expected:
            return
        if time.monotonic() >= deadline:
            raise AssertionError(
                f"{app}: instances/Seed/instance.cfg name is {name!r}, expected {expected!r}"
            )
        time.sleep(0.2)


def exercise(ui, app):
    """Rename the seeded instance through the UI and verify it after restart."""
    if app != "sheep":
        raise ValueError(f"Unknown launcher {app!r}")

    ui.launch(app)
    ui.wait(ORIGINAL_NAME)
    _wait_for_config_name(ui, app, ORIGINAL_NAME)
    ui.capture(f"{app}-01-seed")

    # A tagged fixture can still be selected after an interrupted game run.
    # Always target the seed explicitly before opening the rename dialog.
    ui.click(ORIGINAL_NAME, leftmost=True)
    ui.click("Rename")
    ui.wait("Rename Instance")

    # The name field starts with the existing name selected.
    ui.type(NEW_NAME)
    ui.wait(NEW_NAME)
    ui.capture(f"{app}-02-edit")
    ui.key("enter")

    _wait_for_config_name(ui, app, NEW_NAME)
    ui.wait(NEW_NAME)
    ui.capture(f"{app}-03-renamed")
    ui.stop(app)
    ui.wait_gone(NEW_NAME)

    ui.launch(app)
    ui.wait(NEW_NAME)
    _wait_for_config_name(ui, app, NEW_NAME)
    ui.capture(f"{app}-04-restarted")
    ui.click(NEW_NAME)
    ui.stop(app)

    persisted = ui.instance_name(app)
    if persisted != NEW_NAME:
        raise AssertionError(f"{app} saved {persisted!r} on shutdown")
    return persisted
