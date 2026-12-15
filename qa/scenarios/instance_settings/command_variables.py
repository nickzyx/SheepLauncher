# SPDX-License-Identifier: GPL-3.0-only
"""Verify the read-only custom-command variable reference in Sheep."""

import subprocess

from ax import AXError

from ..instance_management.copy import fixture


VARIABLES = {
    "name": "$INST_NAME — Instance name",
    "id": "$INST_ID — Instance ID (its folder name)",
    "dir": "$INST_DIR — Absolute path to the instance folder",
    "mc-dir": "$INST_MC_DIR — Absolute path to the Minecraft game folder",
    "java": "$INST_JAVA — Java executable used for launch",
    "java-args": (
        "$INST_JAVA_ARGS — Space-separated Java arguments. "
        "Arguments that contain spaces may split incorrectly."
    ),
}


def guest_check(ui, command, failure):
    try:
        ui.shell(command)
    except subprocess.CalledProcessError as error:
        raise AssertionError(f"{failure} (guest status {error.returncode}).") from None


def check_reference(ui, ax, enabled):
    ax.get_by_id("sidebar-overview").click()
    search = ax.get_by_id("editor-settings-search", name="Search instance settings")
    search.wait_until_visible()
    if search.inspect()[:2] != ["AXTextField", "id"]:
        raise AssertionError("Settings search must expose an identified text field.")
    try:
        search.run("value", timeout=0, value="")
    except AXError as error:
        if error.reason != "different":
            raise
        search.run("value", value="command variables")
        search.fill("")
    ax.get_by_id("editor-nav-Version").wait_until_visible()
    search.fill("command variables")
    ax.get_by_id("editor-nav-Version").expect_absent()
    ax.get_by_id("editor-nav-Minecraft").click()
    search.run("value", value="command variables")
    print("Opened the commands reference using the visible instance settings search.", flush=True)

    group_id = "instance-command-variables"
    group = ax.get_by_id(group_id, name="Command variables")
    group.wait_until_visible()
    if group.inspect() != ["AXGroup", "id"]:
        raise AssertionError("Expected a read-only, identified command variables group.")
    for suffix, expected in VARIABLES.items():
        label = ax.within(group_id).get_by_id("instance-command-var-" + suffix, name=expected)
        label.wait_until_visible()
        if label.inspect() != ["AXStaticText", "id"]:
            raise AssertionError("Expected static text for the command variable.")

    field = ax.get_by_role("AXTextField", name="Pre-load command")
    if enabled:
        field.run("value", value="qa-command-fixture")
    else:
        field.expect_absent()
    ax.get_by_id("save-settings").expect_disabled()


def exercise(ui, app):
    with fixture(ui, app, "command_variables") as root:
        base = root + '''
            test -d WoolSource && test ! -L WoolSource && test -f "WoolSource/$tag"
            cfg=WoolSource/instance.cfg
            baseline=WoolSource/config-before-view
            test -f "$cfg" && test ! -L "$cfg" && test ! -L "$baseline"
        '''
        for enabled in (False, True):
            state = "true" if enabled else "false"
            guest_check(ui, base + f'''
                sed -i '' '/^OverrideCommands=/d; /^PreLoadCommand=/d' "$cfg"
                printf '%s\\n' 'OverrideCommands={state}' 'PreLoadCommand=qa-command-fixture' >> "$cfg"
            ''', "Could not set the synthetic command override")
            ui.launch(app)
            ax = ui.ax(app)
            ax.get_by_id("instance/WoolSource").click(45)
            ax.get_by_id("instance-sidebar", name="Selected instance: WoolSource").wait_until_visible()
            guest_check(ui, base + f'''
                grep -iqx 'OverrideCommands={state}' "$cfg"
                cp "$cfg" "$baseline"
            ''', "Could not capture the synthetic instance configuration before viewing")
            check_reference(ui, ax, enabled)
            ui.stop(app, menu=False)
            guest_check(ui, base + 'cmp -s "$cfg" "$baseline"',
                        "Viewing the command variables changed the synthetic instance configuration")
            print(f"Command variables and unchanged configuration verified with override {state}.",
                  flush=True)
