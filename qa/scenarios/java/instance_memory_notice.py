# SPDX-License-Identifier: GPL-3.0-only
"""Check instance memory advice, draft cancellation, and saved limits in Sheep."""

import subprocess

from ax import AXError

from ..instance_management.copy import fixture


ADVICE = {
    "near-capacity": "Maximum memory allocation is close to your system memory capacity.",
    "at-capacity": "Maximum memory allocation meets or exceeds your system memory capacity.",
    "reversed": "Maximum memory is below minimum memory.",
}


def guest_check(ui, command):
    try:
        return ui.shell(command)
    except subprocess.CalledProcessError as error:
        raise AssertionError(f"Guest memory fixture check failed ({error.returncode}).") from None


def open_java(ui, app):
    ui.launch(app)
    ax = ui.ax(app)
    ax.get_by_id("instance/WoolSource").click(45)
    ax.get_by_id("instance-sidebar", name="Selected instance: WoolSource").wait_until_visible()
    ax.get_by_id("sidebar-overview").click()
    ax.get_by_id("editor-nav-Java").click()
    ax.get_by_id("editor-nav-Java", name="Java, selected").wait_until_visible()
    return ax


def expect_unchecked(locator):
    try:
        locator.run("checked", 0)
    except AXError as error:
        if error.reason == "unchecked":
            return
        raise
    raise AssertionError("Expected the memory switch to be off.")


def expect_advice(ax, expected=None):
    if expected:
        control = ax.get_by_id("instance-memory-" + expected, name=ADVICE[expected])
        control.wait_until_visible()
        if control.inspect() != ["AXGroup", "id"]:
            raise AssertionError("Expected a non-interactive accessibility status for memory advice.")
    for state in ADVICE:
        if state != expected:
            ax.get_by_id("instance-memory-" + state).expect_absent()


def saved(ui, base, minimum, maximum, low_warning):
    guest_check(ui, base + f'''
        grep -iqx 'OverrideMemory=true' "$cfg" || exit 61
        grep -qx 'MinMemAlloc={minimum}' "$cfg" || exit 62
        grep -qx 'MaxMemAlloc={maximum}' "$cfg" || exit 63
        grep -iqx 'LowMemWarning={low_warning}' "$cfg" || exit 64
    ''')


def save(ax):
    ax.get_by_id("save-settings").click()
    ax.get_by_id("settings-feedback", name="Instance settings saved.").wait_until_visible()
    ax.get_by_id("save-settings").expect_disabled()


def exercise(ui, app):
    with fixture(ui, app, "java_memory_notice") as root:
        base = root + '''
            cfg=WoolSource/instance.cfg
            test -f "WoolSource/$tag" && test -f "$cfg" && test ! -L "$cfg"
        '''
        total = int(guest_check(ui, '''
            bytes=$(/usr/sbin/sysctl -n hw.memsize) || exit 60
            printf '%s' "$((bytes / 1048576))"
        '''))
        if not 4096 <= total < 1_048_576:
            raise RuntimeError("The guest memory fixture cannot exercise both capacity thresholds.")
        threshold = total * 9 // 10

        guest_check(ui, base + r'''
            printf 'OverrideMemory=true\nMinMemAlloc=512\nMaxMemAlloc=2048\nLowMemWarning=false\n' >> "$cfg"
        ''')
        ax = open_java(ui, app)
        override = ax.get_by_id("instance-memory-override")
        warning = ax.get_by_id("instance-memory-low-warning")
        minimum = ax.get_by_id("instance-memory-minimum")
        maximum = ax.get_by_id("instance-memory-maximum")
        override.expect_checked()
        expect_unchecked(warning)
        for toggle in (override, warning):
            if not {"AXCheckBox", "id", "AXPress"}.issubset(toggle.inspect()):
                raise AssertionError("Expected an actionable accessibility switch.")
        for field, preset in ((minimum, "512"), (maximum, "2048")):
            field.run("value", value=preset)
            if field.inspect()[:2] != ["AXTextField", "id"]:
                raise AssertionError("Expected an identified accessibility text field.")
        ax.get_by_id("save-settings").expect_disabled()
        expect_advice(ax)

        maximum.fill(str(threshold))
        expect_advice(ax)
        maximum.fill(str(threshold + 1))
        expect_advice(ax, "near-capacity")
        minimum.fill(str(total + 1))
        expect_advice(ax, "near-capacity")
        maximum.fill(str(total))
        expect_advice(ax, "at-capacity")
        maximum.fill(str(total + 1))
        expect_advice(ax, "at-capacity")
        saved(ui, base, 512, 2048, "false")
        ax.get_by_id("revert-settings", name="Revert").click()
        minimum.run("value", value="512")
        maximum.run("value", value="2048")
        expect_advice(ax)
        ax.get_by_id("save-settings").expect_disabled()
        saved(ui, base, 512, 2048, "false")
        print("Instance memory capacity thresholds and Revert verified.", flush=True)

        maximum.fill("7")
        expect_advice(ax)
        ax.get_by_id("save-settings").click()
        ax.get_by_id(
            "settings-feedback",
            name="MaxMemAlloc: Enter a whole number between 8 and 1048576 MiB.",
        ).wait_until_visible()
        saved(ui, base, 512, 2048, "false")

        print("Instance memory invalid rejection reached.", flush=True)
        maximum.fill(str(total))
        expect_advice(ax, "at-capacity")
        save(ax)
        expect_advice(ax, "at-capacity")
        saved(ui, base, 512, total, "false")

        # A clean Reload clears the previous save acknowledgement and
        # reinstalls the persisted values without discarding the warning.
        reload_button = ax.get_by_id("revert-settings", name="Reload")
        print("Instance memory capacity save reached.", flush=True)
        reload_button.click()
        ax.get_by_id("settings-feedback").expect_absent()
        reload_button.wait_until_actionable()
        minimum.run("value", value="512")
        maximum.run("value", value=str(total))
        expect_advice(ax, "at-capacity")
        ax.get_by_id("save-settings").expect_disabled()
        saved(ui, base, 512, total, "false")

        print("Instance memory clean reload reached.", flush=True)
        maximum.fill("1024")
        minimum.fill("2048")
        expect_advice(ax, "reversed")
        warning.click()
        warning.expect_checked()
        saved(ui, base, 512, total, "false")
        save(ax)
        minimum.run("value", value="1024")
        maximum.run("value", value="2048")
        expect_advice(ax)
        print("Instance memory normalized save reached.", flush=True)
        ui.stop(app, menu=False)
        saved(ui, base, 1024, 2048, "true")
        print("Instance memory advice allowed Save and reversed limits persisted in order.", flush=True)

        ax = open_java(ui, app)
        override = ax.get_by_id("instance-memory-override")
        override.expect_checked()
        ax.get_by_id("instance-memory-low-warning").expect_checked()
        ax.get_by_id("instance-memory-minimum").run("value", value="1024")
        ax.get_by_id("instance-memory-maximum").run("value", value="2048")
        expect_advice(ax)
        override.click()
        ax.get_by_id("instance-memory-minimum").expect_absent()
        ax.get_by_id("instance-memory-maximum").expect_absent()
        ax.get_by_id("instance-memory-low-warning").expect_absent()
        expect_unchecked(override)
        save(ax)
        ui.stop(app, menu=False)
        guest_check(ui, base + '''
            if grep -Eiq '^(OverrideMemory=true|MinMemAlloc=|MaxMemAlloc=|LowMemWarning=)' "$cfg"; then
                exit 65
            fi
        ''')
        ax = open_java(ui, app)
        override = ax.get_by_id("instance-memory-override")
        override.wait_until_visible()
        expect_unchecked(override)
        ax.get_by_id("instance-memory-maximum").expect_absent()
        expect_advice(ax)
        ui.stop(app, menu=False)
        print("Instance memory inheritance restored and verified after restart.", flush=True)
