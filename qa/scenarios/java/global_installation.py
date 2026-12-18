# SPDX-License-Identifier: GPL-3.0-only
"""Check Java Installation controls with disposable guest preferences and files."""

from contextlib import contextmanager
import shlex
import time
import uuid

from ax import AXError
from .instance_detect import guest_check
from ..launcher_settings import open_page
from ..launcher_settings.mods_toggles import click_switch
from ..modpacks.archives import checked

JAVA_KEYS = (
    "JavaPath", "JavaVersion", "JavaArchitecture", "JavaRealArchitecture", "JavaVendor",
    "JavaSignature", "AutomaticJavaSwitch", "AutomaticJavaDownload", "AutomaticJavaUpdate",
    "IgnoreJavaCompatibility", "IgnoreJavaWizard", "MinMemAlloc", "MaxMemAlloc", "JvmArgs",
)


@contextmanager
def isolated_installation(ui, app, **overrides):
    token = "WoolJava" + uuid.uuid4().hex[:12]
    keys = "|".join(JAVA_KEYS)
    base = f"token={token}\nkeys='^({keys})='\n" + r"""
        set -eu
        umask 077
        cd "$HOME/SheepQA/sheep"
        test -f ../.guest-only
        cfg=sheeplauncher.cfg
        guard="/tmp/$token"
        test -f "$cfg" && test ! -L "$cfg"
        test "$(head -1 "$cfg")" = '[General]'
    """
    guest_check(ui, base + r"""
        mkdir "$guard"
        sed -En "/$keys/p" "$cfg" > "$guard/saved"
        touch "$guard/plain.txt"
    """)
    try:
        initial = {
            "JavaPath": "",
            "MinMemAlloc": "64",
            "MaxMemAlloc": "512",
            "JvmArgs": "-Dsheep.qa.java=true",
            "AutomaticJavaSwitch": "false",
            "AutomaticJavaDownload": "false",
            "AutomaticJavaUpdate": "false",
            "IgnoreJavaCompatibility": "false",
            "IgnoreJavaWizard": "false",
            **overrides,
        }
        values = "".join(f"{key}={value}\n" for key, value in initial.items())
        guest_check(ui, base + f"""
            sed -Ei '' "/$keys/d" "$cfg"
            printf '%s' {shlex.quote(values)} > "$guard/initial"
            sed -i '' "1r $guard/initial" "$cfg"
        """)
        yield base, f"/tmp/{token}/plain.txt"
    finally:
        if ui.process and ui.process.poll() is None:
            ui.stop(app, menu=False)
        guest_check(ui, base + r"""
            test -f "$guard/saved" && test ! -L "$guard/saved"
            sed -Ei '' "/$keys/d" "$cfg"
            sed -i '' "1r $guard/saved" "$cfg"
            sed -En "/$keys/p" "$cfg" | cmp -s - "$guard/saved"
            rm -f "$guard/initial" "$guard/plain.txt" "$guard/saved"
            rmdir "$guard"
        """)


def preferences(ui, app):
    ui.launch(app)
    ax = ui.ax(app)
    ax.get_by_id("instance/Seed", name="WoolTest").wait_until_visible(45)
    open_page(ui, app, "Java")
    ax.get_by_id("java-executable/browse", name="Browse").wait_until_actionable(25)
    return ax


def persisted(ui, base, key, expected):
    deadline = time.monotonic() + 10
    while True:
        value = guest_check(ui, base + f"""sed -n 's/^{key}=//p' "$cfg" """)
        if value == expected:
            return
        if time.monotonic() >= deadline:
            raise AssertionError(f"{key} did not persist the expected fixture value")
        time.sleep(.2)


def dismiss_error(ax, message):
    dialog = ax.within("preferences-status-dialog")
    dialog.get_by_id("preferences-status", name=message).wait_until_visible(30)
    dialog.get_by_id("preferences-status-close", name="Dismiss status").click()
    ax.get_by_id("preferences-status-dialog").expect_absent()


def native_picker(ui, ax, browse, path=None):
    browse.click()
    cancel = ax.get_by_role("AXButton", name="Cancel")
    try:
        cancel.wait_until_actionable(3)
    except AXError as error:
        if error.reason not in ("missing", "unsupported", "window"):
            raise
        ui.wait("Cancel", exact=True)
        if path is None:
            ui.key("esc")
            print("Native Java file sheet cancellation used the keyboard.", flush=True)
            return
    else:
        if path is None:
            cancel.click()
            return
    ui.key("meta-shift-g")
    ui.key("meta-a")
    if path.startswith("~"):
        ui.key("shift-`")
        path = path[1:]
    ui.type(path)
    time.sleep(.8)
    ui.key("enter")
    time.sleep(.8)
    ui.key("enter")
    print("Native Java file sheet selection used Go to Folder keyboard navigation.", flush=True)


def trusted_runtime(ui):
    path = "~/SheepQA/runtime/java17/bin/java"
    runtime, vendor, version, architecture = guest_check(ui, r"""
        set -eu
        java="$HOME/SheepQA/runtime/java17/bin/java"
        jar="$HOME/SheepQA/runtime/SheepLauncher.app/Contents/MacOS/jars/JavaCheck.jar"
        test -x "$java" && test -f "$jar"
        probe=$("$java" -jar "$jar")
        printf '%s\n' "$java"
        for key in java.vendor java.version os.arch; do
            value=$(printf '%s\n' "$probe" | sed -n "s/^$key=//p")
            test -n "$value"
            printf '%s\n' "$value"
        done
    """).splitlines()
    return path, runtime, vendor, version, architecture


def browse(ui, app):
    path, runtime, *_ = trusted_runtime(ui)
    with isolated_installation(ui, app) as (base, plain):
        ax = preferences(ui, app)
        button = ax.get_by_id("java-executable/browse", name="Browse")
        automatic = ax.get_by_id("java-executable-path", name="Automatic")
        automatic.wait_until_visible()
        native_picker(ui, ax, button)
        automatic.wait_until_visible()
        persisted(ui, base, "JavaPath", "")
        native_picker(ui, ax, button, plain)
        dismiss_error(ax, "Choose an executable Java binary.")
        automatic.wait_until_visible()
        persisted(ui, base, "JavaPath", "")
        native_picker(ui, ax, button, path)
        ax.get_by_id("java-executable/reset").wait_until_actionable(30)
        persisted(ui, base, "JavaPath", runtime)
        ui.stop(app, menu=False)
        ax = preferences(ui, app)
        ax.get_by_id("java-executable-path", name="java").wait_until_visible()
        ax.get_by_id("java-executable/reset").wait_until_actionable()
        persisted(ui, base, "JavaPath", runtime)
        print("Global Java browse cancellation, rejection and persisted selection checked.", flush=True)


def test_settings(ui, app):
    _, runtime, *_ = trusted_runtime(ui)
    with isolated_installation(ui, app, JavaPath=runtime) as (base, _):
        ax = preferences(ui, app)
        test = ax.get_by_id("test-prism-java", name="Test")
        test.click()
        dialog = ax.within("preferences-status-dialog")
        result = dialog.get_by_id("java-test-result", name="Java test passed!")
        result.wait_until_visible(30)
        dialog.get_by_id("preferences-status-close", name="Dismiss status").click()
        result.expect_absent()
        test.click()
        result.wait_until_visible(30)
        persisted(ui, base, "JavaPath", runtime)
        ax.get_by_id("java-executable/reset", name="Reset to Automatic").click()
        ax.get_by_id("java-executable-path", name="Automatic").wait_until_visible(25)
        ax.get_by_id("java-test-result").expect_absent()
        test.click()
        dismiss_error(ax, "Select a Java executable before testing.")
        persisted(ui, base, "JavaPath", "")
        print("Global Java test success details and blank path failure checked.", flush=True)


def toggle(ui, ax, key, name, *, enabled=True):
    control = ax.get_by_role("AXCheckBox", name)
    control.wait_until_visible()
    try:
        control.wait_until_actionable(0)
    except AXError as error:
        if error.reason not in ("unsupported", "disabled"):
            raise
        print(f"{key} requires a pointer fallback for {name} ({error.reason}).", flush=True)
        click_switch(ui, name)
    else:
        if not enabled:
            raise AssertionError(f"{key} is actionable while its prerequisite is off")
        control.click()
    return control


SWITCHES = {
    "AutomaticJavaDownload": "Auto-download Mojang Java",
    "AutomaticJavaUpdate": "Auto-update Mojang Java",
    "IgnoreJavaCompatibility": "Skip Java compatibility checks",
    "IgnoreJavaWizard": "Skip Java setup prompt on startup",
}


def setting_toggle(ui, app, key):
    name = SWITCHES[key]
    with isolated_installation(ui, app) as (base, _):
        ax = preferences(ui, app)
        checked(ax.get_by_role("AXCheckBox", name), False)
        checked(toggle(ui, ax, key, name), True)
        persisted(ui, base, key, "true")
        ui.stop(app, menu=False)
        ax = preferences(ui, app)
        checked(ax.get_by_role("AXCheckBox", name), True)
        checked(toggle(ui, ax, key, name), False)
        persisted(ui, base, key, "false")


def dependencies(ui, app):
    detect_key = "AutomaticJavaSwitch"
    download_key = "AutomaticJavaDownload"
    update_key = "AutomaticJavaUpdate"
    download, update = (SWITCHES[key] for key in (download_key, update_key))
    with isolated_installation(ui, app) as (base, _):
        ax = preferences(ui, app)
        detect = ax.get_by_id("java-pin-auto-detect", name="Auto-detect Java version")
        checked(detect, False)
        ax.get_by_id("java-pin-disabled").wait_until_visible()
        checked(toggle(ui, ax, download_key, download, enabled=False), False)
        checked(toggle(ui, ax, update_key, update, enabled=False), False)
        detect.click()
        detect.expect_checked()
        ax.get_by_id("java-pin-edit/17").wait_until_visible(20)
        persisted(ui, base, detect_key, "true")
        checked(toggle(ui, ax, update_key, update, enabled=False), False)
        checked(toggle(ui, ax, download_key, download), True)
        checked(toggle(ui, ax, update_key, update), True)
        for key in (download_key, update_key):
            persisted(ui, base, key, "true")
        ui.stop(app, menu=False)
        ax = preferences(ui, app)
        detect = ax.get_by_id("java-pin-auto-detect")
        detect.expect_checked()
        checked(ax.get_by_role("AXCheckBox", download), True)
        checked(ax.get_by_role("AXCheckBox", update), True)
        checked(toggle(ui, ax, download_key, download), False)
        checked(ax.get_by_role("AXCheckBox", update), False)
        persisted(ui, base, update_key, "false")
        checked(toggle(ui, ax, download_key, download), True)
        checked(toggle(ui, ax, update_key, update), True)
        detect.click()
        checked(detect, False)
        checked(ax.get_by_role("AXCheckBox", download), False)
        checked(ax.get_by_role("AXCheckBox", update), False)
        ax.get_by_id("java-pin-disabled").wait_until_visible()
        for key in (detect_key, download_key, update_key):
            persisted(ui, base, key, "false")
