# SPDX-License-Identifier: GPL-3.0-only
"""Exercise Java pin resolution against synthetic executable names in the guest."""

from contextlib import contextmanager
import uuid

from .instance_detect import guest_check
from ..launcher_settings import open_page


@contextmanager
def isolated_pins(ui, app, *, custom=False):
    token = "WoolPin" + uuid.uuid4().hex[:12]
    base = f"token={token}\n" + r"""
        set -eu
        umask 077
        cd "$HOME/SheepQA/sheep"
        test -f ../.guest-only
        cfg=sheeplauncher.cfg
        guard=".$token"
        test -f "$cfg" && test ! -L "$cfg" && test ! -L "$guard"
        keys='^(AutomaticJavaSwitch|AutomaticJavaDownload|AutomaticJavaUpdate|PinnedJavaPaths)='
    """
    guest_check(ui, base + r"""
        test "$(head -1 "$cfg")" = '[General]'
        mkdir "$guard"
        sed -En "/$keys/p" "$cfg" > "$guard/saved"
        test ! -e "$token" && test ! -L "$token"
        if command -v "$token" >/dev/null; then exit 87; fi
        ln -s /bin/sh "$token"
        touch "$guard/plain"
        test ! -x "$guard/plain"
    """)
    try:
        initial = r'PinnedJavaPaths={\"97\":\"/bin/sh\"}' if custom else ""
        guest_check(ui, base + "initial='" + initial + "'\n" + r"""
            sed -Ei '' "/$keys/d" "$cfg"
            printf 'AutomaticJavaSwitch=false\n' > "$guard/initial"
            if test -n "$initial"; then printf '%s\n' "$initial" >> "$guard/initial"; fi
            sed -i '' "1r $guard/initial" "$cfg"
        """)
        yield token
    finally:
        if ui.process and ui.process.poll() is None:
            ui.stop(app, menu=False)
        guest_check(ui, base + r"""
            test -f "$guard/saved" && test ! -L "$guard/saved"
            sed -Ei '' "/$keys/d" "$cfg"
            sed -i '' "1r $guard/saved" "$cfg"
            sed -En "/$keys/p" "$cfg" | cmp -s - "$guard/saved" || exit 88
            test "$(readlink "$token")" = /bin/sh
            rm "$token" "$guard/initial" "$guard/plain" "$guard/saved"
            rmdir "$guard"
        """)


def button(ax, identifier):
    label = ("Edit Java " + identifier.split("/")[-1] + " pin" if identifier.startswith("edit/")
             else {"browse": "Browse", "detect": "Detect"}[identifier])
    control_id = (f"java-pin/17/{identifier}" if identifier in {"browse", "detect"}
                  else "java-pin-" + identifier)
    control = ax.get_by_id(control_id, name=label).wait_until_actionable()
    if not {"AXButton", "AXPress", "id"}.issubset(control.inspect()):
        raise AssertionError("Expected an actionable pin button")
    return control


def preferences(ui, app, first=False):
    ui.launch(app)
    ui.ax(app).get_by_id("instance/Seed", name="WoolTest").wait_until_visible(45)
    open_page(ui, app, "Java")
    ax = ui.ax(app)
    toggle = ax.get_by_id("java-pin-auto-detect", name="Auto-detect Java version").wait_until_actionable()
    if not {"AXCheckBox", "AXPress", "id"}.issubset(toggle.inspect()):
        raise AssertionError("Expected an actionable automatic Java switch")
    if first:
        ax.get_by_id("java-pin-disabled").wait_until_visible()
        ax.get_by_id("java-pin-edit/17").expect_absent()
        toggle.click()
    toggle.expect_checked()
    return ax


def edit(ax, before, *, major=17):
    button(ax, f"edit/{major}").click()
    field = ax.get_by_id("java-pin-path", name="Pinned Java executable").wait_until_visible()
    if field.inspect()[:2] != ["AXTextField", "id"]:
        raise AssertionError("Expected the pin editor to expose its text field")
    field.run("value", value=before)
    return field


def save(ui, ax, before, value, status, *, key="enter"):
    field = edit(ax, before)
    field.fill(value)
    ui.key(key)
    field.expect_absent()
    path = value.strip()
    if status == "automatic":
        ax.get_by_id("java-pin-automatic/17", name="Automatic").wait_until_visible(20)
        ax.get_by_id("preferences-status-dialog").expect_absent()
    elif status == "missing":
        label = (f"Java 17 could not be found at {path}. The pin was saved. "
                 "Instances can use automatic detection.")
        dialog = ax.within("preferences-status-dialog")
        result = dialog.get_by_id("java-pin-missing/17", name=label).wait_until_visible(20)
        if result.inspect() != ["AXGroup", "id"]:
            raise AssertionError("Expected a non-interactive pin error")
        dialog.get_by_id("preferences-status-close", name="Dismiss status").click()
        ax.get_by_id("preferences-status-dialog").expect_absent()
    else:
        ax.get_by_id("java-pin/17/reset").wait_until_actionable(20)
        ax.get_by_id("preferences-status-dialog").expect_absent()
    print("Pin outcome checked:", status, flush=True)


def exercise(ui, app, mode):
    with isolated_pins(ui, app, custom=mode == "clear") as token:
        ax = preferences(ui, app, first=True)
        if mode == "edit":
            save(ui, ax, "", "  /bin/sh  ", "resolved")
            save(ui, ax, "/bin/sh", "sh", "resolved", key="tab")
            save(ui, ax, "sh", "./" + token, "resolved")
            expected = "./" + token
            edit(ax, expected).fill("canceled")
            ax.get_by_id("java-pin/21/detect").expect_disabled()
            ui.key("esc")
            ax.get_by_id("java-pin-path").expect_absent()
            button(ax, "browse")
            button(ax, "detect").click()
            picker = ax.within("java-detection")
            cancel = picker.get_by_id("java-detect-cancel").wait_until_actionable()
            picker.get_by_id("java-detect-select").expect_disabled()
            picker.get_by_name("Automatic").expect_absent()
            cancel.click()
            ax.get_by_id("java-detection").expect_absent()
            edit(ax, expected)
            ui.key("esc")
            ax.get_by_id("java-pin-path").expect_absent()
        elif mode == "clear":
            save(ui, ax, "", "/bin/sh", "resolved")
            save(ui, ax, "/bin/sh", "   ", "automatic")
            reset = ax.get_by_id("java-pin/17/reset", name="Reset to Automatic")
            reset.expect_absent()
            save(ui, ax, "", "/bin/sh", "resolved")
            other_reset = ax.get_by_id("java-pin/97/reset", name="Reset to Automatic")
            reset.click()
            ax.get_by_id("java-pin-automatic/17", name="Automatic").wait_until_visible(20)
            reset.expect_absent()
            other_reset.wait_until_actionable()
            expected = ""
        else:
            save(ui, ax, "", "./" + token + "-absent", "missing")
            save(ui, ax, "./" + token + "-absent", "." + token + "/plain", "missing")
            plain = "." + token + "/plain"
            guest_check(ui, f"""
                set -eu
                cd "$HOME/SheepQA/sheep"
                test -f ../.guest-only
                test -f "{plain}" && test ! -L "{plain}" || exit 86
                chmod u+x "{plain}"
            """)
            save(ui, ax, plain, plain, "resolved")
            save(ui, ax, plain, token, "missing")
            expected = token
        ui.stop(app, menu=False)
        ax = preferences(ui, app)
        edit(ax, expected)
        ui.key("esc")
        ax.get_by_id("java-pin-path").expect_absent()
        if mode == "clear":
            edit(ax, "/bin/sh", major=97)
            ui.key("esc")
        ui.stop(app, menu=False)
        print("Java pin survived restart with expected value.", flush=True)


def browse(ui, app):
    from .global_installation import dismiss_error, isolated_installation, native_picker, trusted_runtime

    path, runtime, *_ = trusted_runtime(ui)
    with isolated_installation(ui, app) as (_, plain), isolated_pins(ui, app):
        ax = preferences(ui, app, first=True)
        automatic = ax.get_by_id("java-pin-automatic/17", name="Automatic")
        automatic.wait_until_visible()
        native_picker(ui, ax, button(ax, "browse"))
        automatic.wait_until_visible()
        native_picker(ui, ax, button(ax, "browse"), plain)
        dismiss_error(ax, "Choose an executable Java binary.")
        automatic.wait_until_visible()
        native_picker(ui, ax, button(ax, "browse"), path)
        ax.get_by_id("java-pin/17/reset", name="Reset to Automatic").wait_until_actionable(25)
        ax.get_by_id("preferences-status-dialog").expect_absent()
        ui.stop(app, menu=False)
        ax = preferences(ui, app)
        edit(ax, runtime)
        ui.key("esc")
        ax.get_by_id("java-pin-path").expect_absent()
        print("Java 17 browse cancellation, rejection and persisted pin checked.", flush=True)
